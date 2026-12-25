//! What a commit starts in other Sessions, and the inputs it hands on, checked in the sender's
//! append transaction.
use crate::store::{accept, changes::SessionTransaction, sessions};
use enco_kernel::{
    Accepted, Commit, CommitRejection, SessionDelivery, SessionDeliveryKind, StoreError,
};

/// Hand on the commit's inputs in order; the children its facts create have their rows already.
///
/// The first that is rejected rejects the commit.
pub(super) fn deliver(
    tx: &mut SessionTransaction<'_>,
    commit: &Commit,
    documents: Vec<String>,
) -> Result<Result<(), CommitRejection>, StoreError> {
    for (delivery, document) in commit.deliveries.iter().zip(documents) {
        if let Err(reason) = deliver_one(tx, delivery, document)? {
            return Ok(Err(reason));
        }
    }
    Ok(Ok(()))
}

/// Whether the commit starts something in another Session: a child, a message or a delegation.
pub(super) fn starts(commit: &Commit) -> bool {
    commit
        .entries
        .iter()
        .any(|entry| entry.body.created_child().is_some())
        || commit
            .deliveries
            .iter()
            .any(|delivery| !matches!(delivery.kind, SessionDeliveryKind::Boundary))
}

/// Check the recipient's side of one input and write it to the recipient's Inbox.
///
/// A rejection leaves the whole commit unwritten. A duplicate, and a boundary to an archived
/// Session, are not written, and the sender's facts still commit.
fn deliver_one(
    tx: &mut SessionTransaction<'_>,
    delivery: &SessionDelivery,
    document: String,
) -> Result<Result<(), CommitRejection>, StoreError> {
    if let SessionDeliveryKind::Delegation {
        profile,
        working_dir,
    } = &delivery.kind
    {
        let child = sessions::get(tx, delivery.event.session)?
            .ok_or(StoreError::UnknownSession(delivery.event.session))?;
        if child.archived_at.is_some() {
            return Ok(Err(CommitRejection::Archived(child.name)));
        }
        if let Some(requested) = profile
            && *requested != child.profile
        {
            return Ok(Err(CommitRejection::ProfileMismatch {
                current: child.profile,
                requested: requested.clone(),
            }));
        }
        if let Some(requested) = working_dir
            && *requested != child.working_dir
        {
            return Ok(Err(CommitRejection::WorkingDirMismatch {
                current: child.working_dir,
                requested: requested.clone(),
            }));
        }
    }
    let encoded = accept::Encoded {
        event: &delivery.event,
        document,
    };
    match accept::events_in(tx, std::slice::from_ref(&encoded))?[0] {
        Accepted::New | Accepted::Duplicate => Ok(Ok(())),
        Accepted::Inactive => Err(StoreError::Inbox(format!(
            "delivery {} was refused as naming an inactive schedule",
            delivery.event.id
        ))),
        Accepted::Archived => match delivery.kind {
            SessionDeliveryKind::Boundary => Ok(Ok(())),
            SessionDeliveryKind::Message | SessionDeliveryKind::Delegation { .. } => {
                let recipient = sessions::get(tx, delivery.event.session)?
                    .ok_or(StoreError::UnknownSession(delivery.event.session))?;
                Ok(Err(CommitRejection::Archived(recipient.name)))
            }
        },
    }
}
