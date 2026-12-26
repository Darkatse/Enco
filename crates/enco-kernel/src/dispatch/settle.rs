use super::*;

impl SessionActor {
    pub(super) async fn settle(
        &mut self,
        call: CallId,
        execution: Execution,
    ) -> Result<(), StoreError> {
        let Executed {
            outcome,
            action,
            deliveries,
        } = self.executed(execution).await?;
        // The Scheduler reads the schedules again once a change to them is committed.
        let changes_schedules = matches!(action, Some(CallAction::Schedule(_)));
        let body = self.tool_call_settled(call, outcome, action).await?;
        match self.commit_checked(vec![body], None, deliveries).await? {
            CommitOutcome::Committed => {
                if changes_schedules {
                    self.deps.scheduler.changed.notify_one();
                }
                Ok(())
            }
            CommitOutcome::Rejected(reason) => self.reject_settlement(call, reason).await,
        }
    }

    /// The entry that settles `call` with `outcome`, whose images and overlong text the store then
    /// holds.
    pub(crate) async fn tool_call_settled(
        &self,
        call: CallId,
        mut outcome: Outcome,
        action: Option<CallAction>,
    ) -> Result<EntryBody, StoreError> {
        let mut stored = Vec::new();
        if let Outcome::Ok { images, .. } = &outcome {
            for bytes in images {
                match crate::image::store(self.deps.store.as_ref(), bytes).await? {
                    Ok(image) => stored.push(image),
                    Err(error) => {
                        outcome = Outcome::Failed {
                            failure: Failure {
                                code: code::TOOL_FAILED.into(),
                                message: error.to_string(),
                                retryable: false,
                            },
                        };
                        stored.clear();
                        break;
                    }
                }
            }
        }
        let outgoing = if let Outcome::Ok { outgoing, .. } = &mut outcome
            && let Some(outgoing) = outgoing.take()
        {
            Some(crate::outgoing::store(self.deps.store.as_ref(), outgoing).await?)
        } else {
            None
        };
        let mut content = render_text(&outcome);
        let mut full = None;
        if content.len() > limits::TOOL_RESULT_INLINE_BYTES {
            let hash = self.deps.store.put_blob(content.as_bytes()).await?;
            let size = content.len();
            content.truncate(content.floor_char_boundary(limits::TOOL_RESULT_PREVIEW_BYTES));
            content.push_str(&format!(
                "\n[truncated: {size} bytes; full result: {}; it may be cleaned up later]",
                self.deps.portable_blob_path(&hash),
            ));
            full = Some(hash);
        }
        for image in &stored {
            content.push_str(&format!(
                "\n[image: {}, {} bytes, at {}]",
                image.format.mime(),
                image.size,
                self.deps.portable_blob_path(&image.content)
            ));
        }
        Ok(EntryBody::ToolCallSettled {
            call,
            outcome: Settlement::from(&outcome),
            content,
            full,
            images: stored,
            outgoing,
            action,
        })
    }

    /// The outcome an execution settles with, and the facts it records alongside.
    async fn executed(&self, execution: Execution) -> Result<Executed, StoreError> {
        let ok = |value| Outcome::Ok {
            value,
            images: Vec::new(),
            outgoing: None,
        };
        Ok(match execution {
            Execution::Result(outcome) => Executed::outcome(outcome),
            Execution::Schedule(request) => match self.schedule_call(request).await? {
                Ok((change, value)) => Executed {
                    action: change.map(CallAction::Schedule),
                    ..Executed::outcome(ok(value))
                },
                Err(failure) => Executed::outcome(Outcome::Failed { failure }),
            },
            Execution::Delegation(request) => match self.delegation(request).await? {
                Ok((fact, delivery)) => {
                    let value = match &fact.target {
                        DelegationTarget::Created(creation) => format!(
                            "Created child Session `{}` and sent it the message.",
                            creation.name.short_name()
                        ),
                        DelegationTarget::Existing(child) => {
                            format!("Sent the message to `{}`.", child.name.short_name())
                        }
                    };
                    Executed {
                        action: Some(CallAction::Delegated(fact)),
                        deliveries: vec![delivery],
                        ..Executed::outcome(ok(value.into()))
                    }
                }
                Err(failure) => Executed::outcome(Outcome::Failed { failure }),
            },
            Execution::Roam(roam::Decided { to, text }) => Executed {
                action: Some(CallAction::Roam { to }),
                ..Executed::outcome(ok(text.into()))
            },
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
        let outcome = Outcome::Failed { failure };
        let settled = self.tool_call_settled(call, outcome, None).await?;
        self.commit(vec![settled], None).await
    }
}

/// An execution's outcome, with what its settlement records and delivers.
struct Executed {
    outcome: Outcome,
    action: Option<CallAction>,
    deliveries: Vec<crate::SessionDelivery>,
}

impl Executed {
    fn outcome(outcome: Outcome) -> Self {
        Self {
            outcome,
            action: None,
            deliveries: Vec::new(),
        }
    }
}
