//! Log-derived deliveries and their durable settlements.
use super::*;
impl Connection {
    /// Settle the delivery that the hold before this one left in flight, unless what came of it is
    /// recorded by now.
    pub(super) async fn recover_delivery(&mut self) -> Result<(), ChannelError> {
        let Some(delivery) = self.state.sending.clone() else {
            return Ok(());
        };
        if self.delivery_settled(&delivery).await? {
            return self.clear_sending().await;
        }
        self.settle(
            delivery,
            Settlement::Unknown {
                failure: Failure {
                    code: code::INTERRUPTED.into(),
                    message: "the connection stopped while this was being sent; it may have arrived, so it is not sent again".into(),
                    retryable: false,
                },
            },
            Vec::new(),
            Vec::new(),
        )
        .await
    }

    /// Whether what came of `delivery` is recorded.
    ///
    /// The state may not say so: this node may have gone on from an earlier one, or have let go of
    /// a Session whose Log it did not have yet.
    async fn delivery_settled(&self, delivery: &Delivery) -> Result<bool, ChannelError> {
        let settled = self.store.delivery_settled(&self.account, delivery);
        Ok(settled.await?)
    }

    /// Record that no delivery is being sent any more.
    async fn clear_sending(&mut self) -> Result<(), ChannelError> {
        let mut state = self.state.clone();
        state.sending = None;
        self.commit(state, None).await
    }

    pub(super) async fn next_delivery(&mut self) -> Result<(), ChannelError> {
        if self.in_flight.is_some() {
            return Ok(());
        }
        while let Some(session) = self.dirty.pop_first() {
            let mut cursor = self.state.followed[&session].clone();
            let previous = cursor.processed;
            // One that is no more has nothing to deliver, and is put away.
            let Some(entries) = cursor.read_on(&self.kernel, session).await? else {
                continue;
            };
            let mut entries = entries.into_iter();
            let outgoing = loop {
                let next = projection::project(&mut cursor, &self.identity, session, &mut entries);
                match &next {
                    // One with an outcome is not made again.
                    Some((delivery, _)) if self.delivery_settled(delivery).await? => {}
                    _ => break next,
                }
            };
            if let Some((delivery, mut message)) = outgoing {
                let target = delivery.target.clone();
                if self.state.gone.contains(&target) {
                    self.settle(
                        delivery,
                        Settlement::Failed {
                            failure: Failure {
                                code: code::CHANNEL_CONVERSATION_GONE.into(),
                                message: "the conversation no longer exists".into(),
                                retryable: false,
                            },
                        },
                        Vec::new(),
                        Vec::new(),
                    )
                    .await?;
                    continue;
                }
                let routes = &self.state.routes;
                let route = Route::of(&self.kernel, &self.account, routes, &target).await?;
                if !route.leads_to(session) {
                    let Some(session) = unless_gone(self.kernel.session(session).await)? else {
                        continue;
                    };
                    let name = session.name;
                    message.text = format!("[{name}]\n\n{}", message.text);
                }
                let file = match message.file {
                    Some(file) => match self.kernel.outgoing_file(&file).await {
                        Ok(file) => Some(file),
                        Err(KernelError::Store(error @ StoreError::Blob(_))) => {
                            self.settle(
                                delivery,
                                Settlement::Failed {
                                    failure: Failure {
                                        code: "channel.file_unavailable".into(),
                                        message: error.to_string(),
                                        retryable: false,
                                    },
                                },
                                Vec::new(),
                                Vec::new(),
                            )
                            .await?;
                            continue;
                        }
                        Err(error) => return Err(error.into()),
                    },
                    None => None,
                };
                let message = Outgoing {
                    text: message.text,
                    file,
                };
                let mut state = self.state.clone();
                state.sending = Some(delivery.clone());
                self.commit(state, None).await?;
                self.in_flight = Some(InFlight {
                    delivery,
                    task: self.send(target, message),
                });
                break;
            }
            if previous != cursor.processed {
                let mut state = self.state.clone();
                state.followed.insert(session, cursor);
                self.commit(state, None).await?;
            }
        }
        Ok(())
    }

    fn send(
        &self,
        target: String,
        message: Outgoing<FileData>,
    ) -> JoinHandle<Result<Option<transport::Sent>, ChannelError>> {
        tokio::spawn(transport::send(
            self.adapter.clone(),
            self.kernel.clone(),
            self.code,
            target,
            message,
            self.stop.clone(),
            self.pacing.clone(),
        ))
    }

    /// Record what came of the send `flight`; returns the failure that stops the connection, if it
    /// was one.
    pub(super) async fn sent(
        &mut self,
        flight: InFlight,
        result: Result<Result<Option<transport::Sent>, ChannelError>, tokio::task::JoinError>,
    ) -> Result<Option<Fault>, ChannelError> {
        let sent = result.map_err(|error| ChannelError::Task(error.to_string()))??;
        let Some(sent) = sent else {
            // Nothing of it reached the service, so whoever goes on with the account sends it.
            self.clear_sending().await?;
            return Ok(None);
        };
        self.settle(flight.delivery, sent.outcome, sent.messages, sent.origins)
            .await?;
        Ok(sent.fatal)
    }

    /// Record the delivery's outcome and the protocol's IDs for the parts confirmed sent.
    pub(super) async fn settle(
        &mut self,
        delivery: Delivery,
        outcome: Settlement,
        messages: Vec<String>,
        origins: Vec<MappingOrigin>,
    ) -> Result<(), ChannelError> {
        let mut state = self.state.clone();
        if matches!(
            &outcome,
            Settlement::Failed { failure } if failure.code == code::CHANNEL_CONVERSATION_GONE
        ) {
            state.forget(&delivery.target);
        }
        state.sending = None;
        state.followed.insert(
            delivery.session,
            projection::delivered(&self.identity, &delivery),
        );
        self.dirty.insert(delivery.session);
        self.commit(
            state,
            Some(Handled::Delivery(DeliverySettlement {
                delivery,
                outcome,
                messages,
                origins,
                at: self.clock.now(),
            })),
        )
        .await
    }
}
