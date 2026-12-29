//! Channel accounts, which the nodes take and let go of.
use super::*;

impl Script {
    /// A node taking one of a few accounts, also from one that is absent, or letting go of it.
    ///
    /// At times it goes by another hold than the latest, takes the account from a node that is
    /// there, or is no member, each of which the control plane rejects.
    pub(super) fn account(&mut self, model: &Model) -> CommandBody {
        let name = *self.pick(&["one", "two"]).unwrap();
        let account = ChannelAccount::new("service", name);
        let record = model.control.account(&account);
        let latest = record.map(|record| record.hold.epoch);
        let hold = match self.rng.random_range(0..6) {
            0 => Some(Epoch(latest.map_or(1, |latest| latest.0 + 1))),
            _ => latest,
        };
        let holder = record.and_then(|record| record.holder());
        if let (Some(_), Some(held)) = (holder, hold)
            && self.rng.random_bool(0.4)
        {
            let number = 1 + u64::from(self.drawn);
            let end = CommitPos {
                epoch: held,
                number,
            };
            return CommandBody::ReleaseAccount {
                account,
                held,
                end: self.rng.random_bool(0.7).then_some(end),
            };
        }
        let nodes: Vec<_> = model.control.full_nodes().into_iter().collect();
        let node = match (self.rng.random_range(0..8), self.pick(&nodes)) {
            (1.., Some(node)) => *node,
            _ => self.id(),
        };
        let holder = holder.and_then(|holder| model.control.member_record(holder));
        CommandBody::TakeAccount {
            account,
            after: hold,
            node,
            absence: holder.and_then(|holder| holder.absent()),
        }
    }
}
