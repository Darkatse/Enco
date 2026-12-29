//! How commands about who holds a channel account are decided.
use super::{ControlWrite, Founded};
use crate::{AccountRecord, Outcome, ReleaseAccountRejection, Released, TakeAccountRejection};
use enco_core::{AbsenceId, Binding, ChannelAccount, CommitPos, Epoch, NodeId};

impl Founded {
    pub(super) fn take_account(
        &self,
        account: &ChannelAccount,
        after: Option<Epoch>,
        node: NodeId,
        absence: Option<AbsenceId>,
    ) -> Outcome<Epoch, TakeAccountRejection> {
        let record = self.accounts.get(account);
        let holder = record.and_then(AccountRecord::holder);
        let is_free = holder.is_none_or(|holder| {
            holder == node || absence.is_some_and(|absence| self.is_away_in(holder, absence))
        });
        let refused = if record.map(|record| record.hold.epoch) != after {
            Some(TakeAccountRejection::AnotherHold)
        } else if !self.full_nodes().contains(&node) {
            Some(TakeAccountRejection::NotFullNode)
        } else if !is_free {
            Some(TakeAccountRejection::HeldElsewhere)
        } else {
            None
        };
        if let Some(refused) = refused {
            return Outcome::Rejected(refused);
        }
        let first = Binding::first(node);
        let taken = AccountRecord {
            account: account.clone(),
            hold: record.map_or(first, |record| record.hold.next(node)),
            released: None,
        };
        Outcome::Accepted {
            value: taken.hold.epoch,
            writes: vec![ControlWrite::Account(taken)],
        }
    }

    pub(super) fn release_account(
        &self,
        account: &ChannelAccount,
        held: Epoch,
        end: Option<CommitPos>,
    ) -> Outcome<(), ReleaseAccountRejection> {
        let is_held = |record: &&AccountRecord| {
            let binding = record.binding();
            binding.is_some_and(|binding| binding.epoch == held)
        };
        let Some(record) = self.accounts.get(account).filter(is_held) else {
            return Outcome::Rejected(ReleaseAccountRejection::NotHeld);
        };
        let released = AccountRecord {
            released: Some(Released { end }),
            ..record.clone()
        };
        Outcome::Accepted {
            value: (),
            writes: vec![ControlWrite::Account(released)],
        }
    }
}
