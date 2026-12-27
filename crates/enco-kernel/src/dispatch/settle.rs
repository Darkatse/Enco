//! Settling a call: what the actor decides for it, and the entry it writes.
use super::*;

impl SessionActor {
    pub(super) async fn settle(
        &mut self,
        call: CallId,
        returned: Returned,
    ) -> Result<(), StoreError> {
        let Resolved {
            result,
            action,
            deliveries,
        } = self.resolve(returned).await?;
        // The Scheduler reads the schedules again once a change to them is committed.
        let changes_schedules = matches!(action, Some(CallAction::Schedule(_)));
        let settled = EntryBody::ToolCallSettled {
            call,
            result,
            action,
        };
        let committed = self.commit_checked(vec![settled], None, deliveries).await?;
        match committed {
            CommitOutcome::Committed => {
                if changes_schedules {
                    self.deps.scheduler.changed.notify_one();
                }
                Ok(())
            }
            CommitOutcome::Rejected(reason) => self.reject_settlement(call, reason).await,
        }
    }

    /// Answer what a call `returned` for the actor to decide, and give what it settles with.
    async fn resolve(&self, returned: Returned) -> Result<Resolved, StoreError> {
        let ok = |value| Outcome::Ok {
            value,
            images: Vec::new(),
            outgoing: None,
        };
        let mut action = None;
        let mut deliveries = Vec::new();
        let outcome = match returned {
            Returned::Stored(result) => {
                return Ok(Resolved {
                    result,
                    action,
                    deliveries,
                });
            }
            Returned::Outcome(outcome) => outcome,
            Returned::Schedule(request) => match self.schedule_call(request).await? {
                Ok((change, value)) => {
                    action = change.map(CallAction::Schedule);
                    ok(value)
                }
                Err(failure) => Outcome::Failed { failure },
            },
            Returned::Delegation(request) => match self.delegation(request).await? {
                Ok((fact, delivery)) => {
                    let text = match &fact.target {
                        DelegationTarget::Created(creation) => format!(
                            "Created child Session `{}` and sent it the message.",
                            creation.name.short_name()
                        ),
                        DelegationTarget::Existing(child) => {
                            format!("Sent the message to `{}`.", child.name.short_name())
                        }
                    };
                    action = Some(CallAction::Delegated(fact));
                    deliveries.push(delivery);
                    ok(text.into())
                }
                Err(failure) => Outcome::Failed { failure },
            },
            Returned::Roam(roam::Decided { to, text }) => {
                action = Some(CallAction::Roam { to });
                ok(text.into())
            }
        };
        Ok(Resolved {
            result: outcome::store(&self.deps, outcome).await?,
            action,
            deliveries,
        })
    }

    async fn reject_settlement(
        &mut self,
        call: CallId,
        reason: CommitRejection,
    ) -> Result<(), StoreError> {
        let failure = Failure {
            code: code::TOOL_FAILED.into(),
            message: reason.to_string(),
            retryable: false,
        };
        let result = outcome::store(&self.deps, Outcome::Failed { failure }).await?;
        let settled = EntryBody::ToolCallSettled {
            call,
            result,
            action: None,
        };
        self.commit(vec![settled], None).await
    }
}

/// What a call settles with: its result, and what its settlement records and delivers.
struct Resolved {
    result: StoredOutcome,
    action: Option<CallAction>,
    deliveries: Vec<crate::SessionDelivery>,
}
