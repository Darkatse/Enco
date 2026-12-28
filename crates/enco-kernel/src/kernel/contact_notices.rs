//! Telling the roots here that a node lost contact with the rest of the Space, or has it again.
//!
//! No one else would: a Session acts only on an input, and what becomes of a node is none. That a
//! node is gone which is meant to be there concerns the owner, and `main` is where they and Enco
//! speak. That one is back concerns `main` when it was told so, and each root that went on here for
//! it, for only a root can go there.
use crate::{AbsentKind, Contact, ContactHere, StoreError, session::SessionDeps};
use enco_core::*;
use std::sync::Arc;
use tokio::task::JoinHandle;

/// Tell the roots of what becomes of the nodes until the kernel shuts down.
pub(super) fn start(deps: Arc<SessionDeps>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let notices = ContactNotices {
            deps: deps.clone(),
            told_lost: None,
        };
        deps.shutdown.run_until_cancelled(notices.run()).await;
    })
}

struct ContactNotices {
    deps: Arc<SessionDeps>,
    /// Since when this node was out of contact when `main` was told so here, until it is told that
    /// contact is back.
    told_lost: Option<DateTime<Utc>>,
}

impl ContactNotices {
    async fn run(mut self) {
        let mut contact = self.deps.store.contact();
        let mut applied = self.deps.store.applied();
        loop {
            // Seen before anything is read, so nothing that changes after that is missed.
            applied.mark_unchanged();
            let now = contact.borrow_and_update().clone();
            if let Err(error) = self.tell(&now).await {
                tracing::error!(%error, "a root was not told what became of a node");
            }
            // A tree that came here may have heard elsewhere that a node was gone.
            tokio::select! {
                changed = contact.changed() => if changed.is_err() {
                    return;
                },
                Ok(()) = applied.changed() => {}
            }
        }
    }

    /// Tell each root what it has not been told yet of how things stand by `contact`.
    ///
    /// What it was told before is written again under the same identity, and so accepted once.
    async fn tell(&mut self, contact: &Contact) -> Result<(), StoreError> {
        let store = &self.deps.store;
        let main = store.session_by_name(MAIN_SESSION).await?;
        let (of_this_node, told_lost) = match &main {
            Some(main) => self.of_this_node(main, contact.here),
            None => (None, self.told_lost),
        };
        let gone = main.iter();
        let gone = gone.flat_map(|main| self.who_is_gone(main.id, contact));
        let back = self.who_is_back(main.as_ref(), contact).await?;
        let notices: Vec<_> = of_this_node.into_iter().chain(gone).chain(back).collect();
        if !notices.is_empty() {
            store.accept(&notices, None).await?;
        }
        self.told_lost = told_lost;
        Ok(())
    }

    /// What `main` is told of this node while it is here, and what [`Self::told_lost`] is then.
    ///
    /// It is told once that contact is lost, as long as it may go on, and that contact is back once
    /// that has held for a while.
    fn of_this_node(
        &self,
        main: &SessionRecord,
        here: ContactHere,
    ) -> (Option<Event>, Option<DateTime<Utc>>) {
        let node = self.deps.store.node();
        if main.binding.node != node.id {
            // The other nodes tell it there.
            return (None, None);
        }
        match (here, self.told_lost) {
            (ContactHere::Lost(lost), None) if !lost.trees_wait => {
                let id = EventId::of_lost_contact(node.id, lost.since, main.id);
                let change = ContactChange::Lost { at: lost.since };
                let notice = self.notice(id, main.id, node, change);
                (Some(notice), Some(lost.since))
            }
            (ContactHere::Steady, Some(since)) => {
                let id = EventId::of_lost_contact(node.id, since, main.id).once_back();
                (
                    Some(self.notice(id, main.id, node, ContactChange::Back)),
                    None,
                )
            }
            (_, told_lost) => (None, told_lost),
        }
    }

    /// What `main` is told, wherever it is, of each node that is gone and is meant to be there.
    ///
    /// Every node tells it, under one identity, so it hears once.
    fn who_is_gone(&self, main: SessionId, contact: &Contact) -> impl Iterator<Item = Event> {
        let absent = contact.absent.iter();
        let missed = absent.filter(|absent| absent.gone && absent.kind.is_missed());
        missed.map(move |absent| {
            let change = ContactChange::Gone {
                since: absent.since,
                only_votes: absent.kind == AbsentKind::Witness,
            };
            let id = EventId::of_absence(absent.absence, main);
            self.notice(id, main, absent.node.clone(), change)
        })
    }

    /// What each root here is told of the nodes that are back, if it heard that they were gone.
    async fn who_is_back(
        &self,
        main: Option<&SessionRecord>,
        contact: &Contact,
    ) -> Result<Vec<Event>, StoreError> {
        if contact.back.is_empty() {
            return Ok(Vec::new());
        }
        let store = &self.deps.store;
        let heard = store.absences_heard_of(main.map(|main| main.id)).await?;
        let view = self.deps.registry.view();
        let profiles = &view.config.kernel.profiles;
        let told = heard.into_iter().filter_map(|(root, absence)| {
            let node = contact.back.iter().find(|back| back.id == absence.node)?;
            let is_main = main.is_some_and(|main| main.id == root.id);
            // Without the owner's context a root goes nowhere.
            let concerns = is_main || profiles.get(&root.profile)?.owner_context;
            let id = EventId::of_absence(absence, root.id).once_back();
            concerns.then(|| self.notice(id, root.id, node.clone(), ContactChange::Back))
        });
        Ok(told.collect())
    }

    /// The input with which Enco tells `session` what became of the contact of `node`.
    fn notice(
        &self,
        id: EventId,
        session: SessionId,
        node: NodeRef,
        change: ContactChange,
    ) -> Event {
        Event {
            id,
            session,
            source: EventSource::Enco,
            body: EventBody::Contact(ContactNotice { node, change }),
            received_at: self.deps.clock.now(),
        }
    }
}
