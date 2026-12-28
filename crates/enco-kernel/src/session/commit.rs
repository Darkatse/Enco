use super::*;
use crate::{
    Commit, CommitOutcome, CommitRejection, PlanWrite, SessionDelivery, SessionDeliveryKind,
    StoreError,
};

impl SessionActor {
    pub(crate) async fn commit(
        &mut self,
        bodies: Vec<EntryBody>,
        plan: Option<Arc<PlanWrite>>,
    ) -> Result<(), StoreError> {
        let outcome = self.commit_checked(bodies, plan, Vec::new()).await?;
        outcome.committed()
    }

    /// As [`Self::commit`], with the inputs that it hands to Sessions, `deliveries`; whether it was
    /// committed, or why it was rejected.
    ///
    /// While this node is out of contact for too long this waits, holding what is to be written:
    /// the Session starts nothing before that is recorded, so it stands still where it is. Contact
    /// comes back, and it goes on as if nothing had been; or another node takes the tree over, and
    /// this hold ends.
    pub(crate) async fn commit_checked(
        &mut self,
        bodies: Vec<EntryBody>,
        plan: Option<Arc<PlanWrite>>,
        mut deliveries: Vec<SessionDelivery>,
    ) -> Result<CommitOutcome, StoreError> {
        let entries: Vec<_> = bodies
            .into_iter()
            .enumerate()
            .map(|(i, body)| Entry {
                pos: LogPos {
                    // The hold this actor serves, whichever the tree is in by now.
                    epoch: self.tree.epoch,
                    seq: Seq(self.next + i as u64),
                },
                at: self.deps.clock.now(),
                body,
            })
            .collect();
        let mut delivery = self.delivery.clone();
        for entry in &entries {
            if let Some(boundary) = delivery.step(entry)
                && let Some(parent) = &self.session.parent
                && boundary.destination == Some(ReplyDestination::Parent)
                && let Some(content) = boundary.deliverable
            {
                deliveries.push(self.report(parent.id, entry, content));
            }
        }
        let write = Arc::new(Commit {
            entries,
            plan,
            deliveries,
        });
        // A child is created with a profile the registered configuration defines now. A
        // registration that removes it afterwards fails the child's next Round instead.
        let view = self.deps.registry.view();
        let undefined = write
            .entries
            .iter()
            .filter_map(|entry| entry.body.created_child())
            .find(|child| !view.config.kernel.profiles.contains_key(&child.profile));
        if let Some(child) = undefined {
            return Ok(CommitOutcome::Rejected(CommitRejection::ProfileUnknown(
                child.profile.clone(),
            )));
        }
        let (store, session) = (&self.deps.store, self.session.id);
        let outcome = loop {
            match store.commit(session, Arc::clone(&write)).await {
                Err(StoreError::OutOfContact) => {
                    let in_contact = store.until_in_contact();
                    let Some(waited) = self.tree.stop.run_until_cancelled(in_contact).await else {
                        return Err(StoreError::OutOfContact);
                    };
                    waited?;
                }
                outcome => break outcome?,
            }
        };
        if let CommitOutcome::Committed = &outcome {
            let entries = Arc::unwrap_or_clone(write).entries;
            self.delivery = delivery;
            self.next += entries.len() as u64;
            self.tail
                .extend(self.deps.store.as_ref(), self.session.id, entries)
                .await?;
        }
        Ok(outcome)
    }

    /// Record a boundary's content as an input from this child to its parent.
    fn report(&self, parent: SessionId, entry: &Entry, content: Deliverable) -> SessionDelivery {
        let (body, kind) = match content {
            Deliverable::Reply(text) => (
                EventBody::SessionMessage(Outgoing { text, file: None }),
                SessionDeliveryKind::Boundary,
            ),
            Deliverable::Message(outgoing) => (
                EventBody::SessionMessage(outgoing),
                SessionDeliveryKind::Message,
            ),
            Deliverable::RunEnded(end) => (
                EventBody::ChildRunEnded { end },
                SessionDeliveryKind::Boundary,
            ),
        };
        SessionDelivery {
            event: Event {
                id: EventId::new(),
                session: parent,
                source: EventSource::Child(self.session.reference()),
                body,
                received_at: entry.at,
            },
            kind,
        }
    }
}
