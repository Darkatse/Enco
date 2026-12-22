//! The link's tasks: the one that accepts connections, and the one that takes up the nodes'
//! records.
//!
//! That one starts a task for each member the link meets, which dials the member whenever this
//! node is to, and one to probe each relay the link pins.
use super::{Known, Met, Shared};
use crate::{
    admission::Admitted,
    joining::JOIN_ALPN,
    peer::Peer,
    record::Record,
    relay::{MemberRelay, RelayServer, iroh_relay_url, parse_certificate, probe},
    route::{Route, redial_delay, route},
};
use enco_core::{Addresses, Member, NodeId, Relay};
use enco_host::KnownNodes;
use iroh::endpoint::Incoming as Arriving;
use std::{
    any::Any,
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    net::SocketAddr,
    sync::{Arc, PoisonError},
};
use tokio::{sync::watch, task::JoinSet};
use tokio_util::sync::CancellationToken;

/// Tasks of the link that each end by themselves once the link stops, and the first panic among
/// them.
#[derive(Default)]
struct Supervised {
    running: JoinSet<()>,
    panicked: Option<Box<dyn Any + Send>>,
}

impl Supervised {
    fn spawn(&mut self, task: impl Future<Output = ()> + Send + 'static) {
        self.running.spawn(task);
    }

    /// Wait until one of the tasks has ended; none when none is running.
    ///
    /// A task that panics leaves the others running.
    async fn ended(&mut self) -> Option<()> {
        let ended = self.running.join_next().await?;
        let panic = ended.err().and_then(|error| error.try_into_panic().ok());
        self.panicked = self.panicked.take().or(panic);
        Some(())
    }

    /// Wait for `stop`, then until every task has ended; a panic among them is raised again, so
    /// that closing the link reports it.
    async fn finish(mut self, stop: &CancellationToken) {
        stop.cancelled().await;
        while self.ended().await.is_some() {}
        if let Some(panic) = self.panicked {
            std::panic::resume_unwind(panic);
        }
    }
}

/// Accept connections until `stop`, each in a task of its own.
pub(super) async fn accept(shared: Arc<Shared>, stop: CancellationToken) {
    let mut receiving = Supervised::default();
    loop {
        tokio::select! {
            () = stop.cancelled() => break,
            arrived = shared.endpoint.accept() => {
                let Some(arrived) = arrived else { break };
                receiving.spawn(receive(shared.clone(), arrived, stop.clone()));
            }
            Some(()) = receiving.ended() => {}
        }
    }
    receiving.finish(&stop).await;
}

/// Complete the handshake of `arrived` and hold its exchange; when the other end proved to be
/// a member, keep the connection until it closes or `stop`.
///
/// A node that was removed from the Space is told so instead.
async fn receive(shared: Arc<Shared>, arrived: Arriving, stop: CancellationToken) {
    let received = async {
        let connection = match arrived.accept() {
            Ok(accepting) => accepting.await.map_err(|error| format!("{error:#}")),
            Err(error) => Err(error.to_string()),
        };
        let connection = match connection {
            Ok(connection) => connection,
            Err(error) => {
                tracing::debug!(%error, "an incoming connection did not complete its handshake");
                return;
            }
        };
        match connection.alpn() {
            JOIN_ALPN => {
                let result = shared.this.hear(&connection, &shared.applicants).await;
                if let Err(failure) = result {
                    tracing::info!(?failure, "a node that asked to join was not answered");
                }
            }
            _ => {
                // The handshake has proven the dialer's endpoint key, so a failed attempt is
                // recorded on the member whose record names it, whichever end dialed.
                let endpoint = connection.remote_id();
                let known = |node| shared.known(node);
                match shared.this.accept(connection, known).await {
                    Ok((Known::Member(peer), admitted)) => shared.keep(&peer, admitted).await,
                    Ok((Known::Removed(_), admitted)) => admitted.tell_removed(),
                    Err(failure) => {
                        if let Some(peer) = shared.peer_keyed(endpoint) {
                            peer.failed(failure.clone());
                        }
                        tracing::info!(?failure, "an incoming connection was not admitted");
                    }
                }
            }
        }
    };
    stop.run_until_cancelled(received).await;
}

/// The one writer of what the link takes from the nodes' records.
///
/// It parts with the nodes that were removed, serves the relay this node's record declares, pins
/// and probes the relays the members' records declare, gives the endpoint this node's addresses,
/// and meets the other members, each of which a task of its own dials.
pub(super) struct Aligner {
    shared: Arc<Shared>,
    /// The relay this node serves; none when its record declares none, or it did not start.
    server: Option<RelayServer>,
    /// The declared addresses the endpoint was given as where it is reached.
    advertised: BTreeSet<SocketAddr>,
    /// The task that probes each relay the link pins, by the member that runs it.
    probing: BTreeMap<NodeId, CancellationToken>,
    tasks: Supervised,
    stop: CancellationToken,
}

impl Aligner {
    /// The aligner of the link whose tasks share `shared`, until `stop`.
    pub(super) fn new(shared: Arc<Shared>, stop: CancellationToken) -> Self {
        Self {
            shared,
            server: None,
            advertised: BTreeSet::new(),
            probing: BTreeMap::new(),
            tasks: Supervised::default(),
            stop,
        }
    }

    /// Take up `nodes` as they are now.
    ///
    /// That is the removed nodes it parts with, the relay this node serves and whom it lets
    /// through, the relays the link pins, where the endpoint says it is reached, and the members
    /// it meets and dials.
    pub(super) async fn apply(&mut self, nodes: &KnownNodes) {
        let members = &nodes.members;
        // Before the relays: a removed node may be connected through one of its own, which is
        // pinned no more once it is removed.
        self.part(&nodes.removed);
        self.shared.access.admit(nodes);
        let own = members
            .iter()
            .find(|member| member.node == self.shared.this.node);
        self.serve(own.and_then(|member| member.relay.as_ref()))
            .await;
        let relays_changed = self.pin(members).await;
        if let Some(own) = own {
            self.advertise(&own.addresses).await;
        }
        self.meet(members, own, relays_changed);
    }

    /// Take up each change of `nodes` until the link stops; then wait until the tasks this
    /// started have ended.
    ///
    /// The relay this node serves is stopped last, once the endpoint has closed.
    pub(super) async fn follow(mut self, mut nodes: watch::Receiver<Arc<KnownNodes>>) {
        let mut watching = true;
        loop {
            tokio::select! {
                () = self.stop.cancelled() => break,
                changed = nodes.changed(), if watching => match changed {
                    Ok(()) => {
                        let now = nodes.borrow_and_update().clone();
                        self.apply(&now).await;
                    }
                    // Without the nodes' source there is nothing further to take up.
                    Err(_) => watching = false,
                },
                Some(()) = self.tasks.ended() => {}
            }
        }
        // Each dialing task ends with `stop`, and each probing one with its token, a child of it.
        self.tasks.finish(&self.stop).await;
        self.shared.closed.cancelled().await;
        if let Some(server) = self.server.take() {
            server.shutdown().await;
        }
    }

    /// Serve `declared`, the relay this node's record declares, in place of the one served
    /// before; serve none when it declares none.
    ///
    /// A relay that did not start is tried again when the record declares another, and when
    /// Enco restarts.
    async fn serve(&mut self, declared: Option<&Relay>) {
        let taken_up = self
            .shared
            .serving()
            .as_ref()
            .map(|(relay, _)| relay.clone());
        if taken_up.as_ref() == declared {
            return;
        }
        if let Some(server) = self.server.take() {
            server.shutdown().await;
        }
        let serving = match declared {
            None => None,
            Some(relay) => {
                let started =
                    RelayServer::start(relay, &self.shared.relay_file, self.shared.access.clone());
                let not_served = match started.await {
                    Ok(server) => {
                        self.server = Some(server);
                        None
                    }
                    Err(why) => {
                        tracing::error!(url = %relay.url, %why, "this node does not serve its relay");
                        Some(why)
                    }
                };
                Some((relay.clone(), not_served))
            }
        };
        *self
            .shared
            .serving
            .write()
            .unwrap_or_else(PoisonError::into_inner) = serving;
    }

    /// Pin and probe the relays `members` declare, in place of those before; whether that
    /// changed which relays are pinned or to which certificates.
    async fn pin(&mut self, members: &[Member]) -> bool {
        let before = self.shared.relays().clone();
        let mut after = BTreeMap::new();
        for member in members {
            let Some(declared) = &member.relay else {
                continue;
            };
            let relay = match before.get(&member.node) {
                Some(relay) if relay.declared() == declared => relay.clone(),
                _ => self.track(member.node, declared),
            };
            after.insert(member.node, relay);
        }
        for node in before.keys().filter(|node| !after.contains_key(node)) {
            if let Some(probing) = self.probing.remove(node) {
                probing.cancel();
            }
        }
        let pinned = after.values().filter_map(|relay| {
            let url = iroh_relay_url(&relay.declared().url);
            Some((url, relay.pinned()?.clone()))
        });
        let changed = self
            .shared
            .pinned
            .update(&self.shared.endpoint, pinned.collect())
            .await;
        *self
            .shared
            .relays
            .write()
            .unwrap_or_else(PoisonError::into_inner) = after;
        changed
    }

    /// Take up `declared`, the relay member `node`'s record declares: pin it and start probing
    /// it, or say why its certificate cannot be read.
    fn track(&mut self, node: NodeId, declared: &Relay) -> MemberRelay {
        if let Some(probing) = self.probing.remove(&node) {
            probing.cancel();
        }
        match parse_certificate(&declared.certificate) {
            Ok(cert) => {
                let (probed, probes) = watch::channel(None);
                let stop = self.stop.child_token();
                let url = declared.url.clone();
                self.tasks
                    .spawn(probe(url, cert.clone(), probed, stop.clone()));
                self.probing.insert(node, stop);
                MemberRelay::Pinned {
                    declared: declared.clone(),
                    cert,
                    probed: probes,
                }
            }
            Err(reason) => MemberRelay::Unreadable {
                declared: declared.clone(),
                reason,
            },
        }
    }

    /// Give the endpoint the addresses `declared` names at the ports it listens at, as where it
    /// is reached, in place of those given before.
    async fn advertise(&mut self, declared: &Addresses) {
        let reached: BTreeSet<_> = declared
            .iter()
            .filter(|&address| self.shared.bound.binds(address))
            .collect();
        for address in self.advertised.difference(&reached) {
            self.shared.endpoint.remove_external_addr(address).await;
        }
        for address in reached.difference(&self.advertised).copied() {
            self.shared.endpoint.add_external_addr(address).await;
        }
        self.advertised = reached;
    }

    /// Meet each of `members` the link has not met, and take up where each member it met is
    /// reached; `own` is this node's record.
    ///
    /// A member's record is read once, when the link meets it; its keys do not change. One whose
    /// record cannot be read is reported and not linked: what stands for it is why. When the
    /// pinned relays changed, as `relays_changed` says, each member this node is to dial is tried
    /// again at once.
    fn meet(&mut self, members: &[Member], own: Option<&Member>, relays_changed: bool) {
        let this = self.shared.this.node;
        let undeclared = Addresses::default();
        let here = own.map_or(&undeclared, |own| &own.addresses);
        let relayed = !self.shared.pinned.urls().is_empty();
        let mut met = self
            .shared
            .met
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        for member in members.iter().filter(|member| member.node != this) {
            let route = route(here, &member.addresses, relayed);
            match met.entry(member.node) {
                Entry::Occupied(met) => {
                    if let Ok(Known::Member(peer)) = met.get() {
                        peer.update(member.addresses.clone(), route);
                        if relays_changed {
                            peer.wake();
                        }
                    }
                }
                Entry::Vacant(unmet) => {
                    if let Ok(Known::Member(peer)) = unmet.insert(read(this, member, route)) {
                        let (shared, stop) = (self.shared.clone(), self.stop.clone());
                        self.tasks.spawn(dial(shared, peer.clone(), stop));
                    }
                }
            }
        }
    }

    /// Part with each of the `removed` nodes the link met as a member: dial it no more, and tell
    /// it so on the connections held with it.
    ///
    /// One the link is not connected with is told once it dials and proves itself. One whose
    /// record cannot be read could not, so the link holds nothing of it.
    fn part(&self, removed: &[Member]) {
        let mut met = self
            .shared
            .met
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        for node in removed {
            let record = match met.remove(&node.node) {
                Some(Ok(Known::Removed(record))) => Some(record),
                Some(Ok(Known::Member(peer))) => {
                    peer.removed.cancel();
                    Some(peer.record.clone())
                }
                Some(Err(_)) | None => Record::read(node).ok().map(Arc::new),
            };
            if let Some(record) = record {
                met.insert(node.node, Ok(Known::Removed(record)));
            }
        }
    }
}

/// The peer of `member`, as node `this` meets it by `route`, or why its record cannot be read.
fn read(this: NodeId, member: &Member, route: Route) -> Met {
    let read = Record::read(member);
    if let Err(invalid) = &read {
        tracing::error!(name = %member.name, %invalid, "a member of the Space is not linked");
    }
    let peer = Peer::new(this, read?, member.addresses.clone(), route);
    Ok(Known::Member(Arc::new(peer)))
}

/// Keep this node connected with `peer` until `stop`, or until either of the two is removed from
/// the Space, dialing it whenever this node is to.
///
/// A connection it dialed is held until it closes, as one the member dialed is: a change of
/// where the member is reached says only how it is dialed the next time.
async fn dial(shared: Arc<Shared>, peer: Arc<Peer>, stop: CancellationToken) {
    let dialing = async {
        loop {
            let admitted = tokio::select! {
                biased;
                () = peer.removed.cancelled() => return,
                () = shared.removed.cancelled() => return,
                admitted = next_dialed(&shared, &peer) => admitted,
            };
            // A removal does not cut this short: it is here that the member is told of it.
            shared.keep(&peer, admitted).await;
        }
    };
    stop.run_until_cancelled(dialing).await;
}

/// The next connection this node dials with `peer`, once this node is to dial it.
async fn next_dialed(shared: &Shared, peer: &Peer) -> Admitted {
    loop {
        peer.to_dial().await;
        tokio::select! {
            admitted = connect(shared, peer) => return admitted,
            () = peer.not_to_dial() => {}
        }
    }
}

/// Dial `peer` until an attempt succeeds, waiting longer after each that fails; a change of
/// where the member is reached ends the wait.
async fn connect(shared: &Shared, peer: &Peer) -> Admitted {
    let mut failed = 0;
    loop {
        match shared.attempt(peer).await {
            Ok(admitted) => return admitted,
            Err(failure) => {
                failed += 1;
                peer.failed(failure);
                tokio::select! {
                    () = tokio::time::sleep(redial_delay(failed)) => {}
                    () = peer.woken() => failed = 0,
                }
            }
        }
    }
}
