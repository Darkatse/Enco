//! What the runs came across.

/// What some run came across. The checks say little unless all of it happened in some run.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Met {
    /// A command arrived again and changed nothing.
    pub(super) repeated_command: bool,
    /// The control plane rejected a registration whose number did not follow the latest.
    pub(super) rejected_registration: bool,
    /// The control plane rejected a value not sealed to exactly the full nodes.
    pub(super) rejected_secret: bool,
    /// A secret was set again after its removal.
    pub(super) secret_set_after_removal: bool,
    /// A memory was corrected.
    pub(super) memory_corrected: bool,
    /// A memory was forgotten.
    pub(super) memory_forgotten: bool,
    /// A node joined, and a secret's value was sealed anew for it.
    pub(super) value_sealed_anew: bool,
    /// A witness joined while a secret held a value.
    pub(super) witness_joined: bool,
    /// A full node declared that it is often offline.
    pub(super) often_offline: bool,
    /// Others came to vote in place of the founder.
    pub(super) founder_votes_no_more: bool,
    /// The control plane rejected a join whose secrets were not those it was to carry.
    pub(super) rejected_join: bool,
    /// A node joined under the name of one that was removed.
    pub(super) name_used_again: bool,
    /// A root's archive took a child with it.
    pub(super) child_archived_with_its_root: bool,
    /// A database met a root already archived, and gave it no row.
    pub(super) root_met_archived: bool,
    /// A tree came back to the node after another held it.
    pub(super) tree_came_back: bool,
    /// A node that was absent came back.
    pub(super) back_from_absence: bool,
    /// A tree was taken over for its holder was absent.
    pub(super) taken_over_from_absent: bool,
    /// The control plane refused that, for the holder was back.
    pub(super) holder_was_back: bool,
    /// A channel account was taken from a node that was absent.
    pub(super) account_taken_from_absent: bool,
    /// A node let go of a channel account.
    pub(super) account_let_go_of: bool,
    /// A command was withdrawn before it was decided.
    pub(super) withdrawn_command: bool,
    /// A snapshot replaced the registrations under references the node held to them.
    pub(super) snapshot_under_references: bool,
    /// A database was closed and opened again.
    pub(super) reopened: bool,
    /// An apply failed at its last write, and left nothing behind.
    pub(super) failed_apply: bool,
    /// The node followed through a registration past another it had not followed.
    pub(super) followed_past_a_registration: bool,
}

impl Met {
    pub(super) fn all() -> Self {
        Self {
            repeated_command: true,
            rejected_registration: true,
            rejected_secret: true,
            secret_set_after_removal: true,
            memory_corrected: true,
            memory_forgotten: true,
            value_sealed_anew: true,
            witness_joined: true,
            often_offline: true,
            founder_votes_no_more: true,
            rejected_join: true,
            name_used_again: true,
            child_archived_with_its_root: true,
            root_met_archived: true,
            tree_came_back: true,
            back_from_absence: true,
            taken_over_from_absent: true,
            holder_was_back: true,
            account_taken_from_absent: true,
            account_let_go_of: true,
            withdrawn_command: true,
            snapshot_under_references: true,
            reopened: true,
            failed_apply: true,
            followed_past_a_registration: true,
        }
    }

    pub(super) fn or(self, other: Self) -> Self {
        Self {
            repeated_command: self.repeated_command || other.repeated_command,
            rejected_registration: self.rejected_registration || other.rejected_registration,
            rejected_secret: self.rejected_secret || other.rejected_secret,
            secret_set_after_removal: self.secret_set_after_removal
                || other.secret_set_after_removal,
            memory_corrected: self.memory_corrected || other.memory_corrected,
            memory_forgotten: self.memory_forgotten || other.memory_forgotten,
            value_sealed_anew: self.value_sealed_anew || other.value_sealed_anew,
            witness_joined: self.witness_joined || other.witness_joined,
            often_offline: self.often_offline || other.often_offline,
            founder_votes_no_more: self.founder_votes_no_more || other.founder_votes_no_more,
            rejected_join: self.rejected_join || other.rejected_join,
            name_used_again: self.name_used_again || other.name_used_again,
            child_archived_with_its_root: self.child_archived_with_its_root
                || other.child_archived_with_its_root,
            root_met_archived: self.root_met_archived || other.root_met_archived,
            tree_came_back: self.tree_came_back || other.tree_came_back,
            back_from_absence: self.back_from_absence || other.back_from_absence,
            taken_over_from_absent: self.taken_over_from_absent || other.taken_over_from_absent,
            holder_was_back: self.holder_was_back || other.holder_was_back,
            account_taken_from_absent: self.account_taken_from_absent
                || other.account_taken_from_absent,
            account_let_go_of: self.account_let_go_of || other.account_let_go_of,
            withdrawn_command: self.withdrawn_command || other.withdrawn_command,
            snapshot_under_references: self.snapshot_under_references
                || other.snapshot_under_references,
            reopened: self.reopened || other.reopened,
            failed_apply: self.failed_apply || other.failed_apply,
            followed_past_a_registration: self.followed_past_a_registration
                || other.followed_past_a_registration,
        }
    }
}
