//! A messaging service as Telegram is: it keeps what the owner writes until a node reads on after
//! it, whichever node that is, and gives it to none after that. It remembers which node asked it for
//! what, so a test sees who spoke for the account.
use super::*;
use enco_kernel::ChannelSettings;
use std::collections::BTreeSet;
use tokio::sync::watch;

/// The service, as every node reaches it.
#[derive(Clone, Default)]
pub struct Service(watch::Sender<State>);

#[derive(Clone, Default)]
struct State {
    /// What the owner wrote.
    written: Vec<Wrote>,
    /// How many of those it has let go of.
    let_go: usize,
    /// Every request, in order: the node that sent it, and the text when it was to be shown.
    requests: Vec<(&'static str, Option<String>)>,
    /// How often it was told to show that the Agent is working.
    signs: usize,
    /// The nodes it does not answer.
    unreachable: BTreeSet<&'static str>,
    /// The nodes it tells which account they have, and answers nothing else.
    barred: BTreeSet<&'static str>,
    /// Whether it takes its time with what is to be shown.
    slow: bool,
    /// Whether what it answers is lost once it has shown something.
    unheard: bool,
}

/// What the owner wrote, and where.
#[derive(Clone)]
struct Wrote {
    conversation: &'static str,
    what: What,
}

#[derive(Clone)]
enum What {
    Message(String),
    /// Which Session the conversation goes to from then on.
    Select(String),
    /// A backtrack to what the owner wrote as the message of this number.
    GoBackTo(usize),
    /// Which Session the node that reads it is to take over.
    TakeOver(String),
    /// The work going on in the conversation is to stop.
    Cancel,
    /// The conversation is a group, which everyone in it may ask from then on.
    OpenToEveryone,
    /// Another member of the group asks something there.
    Asked(String),
}

impl State {
    fn keeps_anything(&self) -> bool {
        self.let_go < self.written.len()
    }

    /// Whether it does what `node` asks for the account.
    fn serves(&self, node: &'static str) -> bool {
        !self.unreachable.contains(node) && !self.barred.contains(node)
    }
}

/// How long a slow service takes to show something.
const SLOWLY: Duration = Duration::from_secs(2);

impl Service {
    /// Have the owner write `text`.
    pub fn write(&self, text: &str) {
        self.write_in("chat", text);
    }

    /// Have the owner write `text` in another conversation than the usual one.
    pub fn write_in(&self, conversation: &'static str, text: &str) {
        self.took(conversation, What::Message(text.into()));
    }

    /// Have the owner send the conversation to the Session `name`.
    pub fn select(&self, name: &str) {
        self.select_in("chat", name);
    }

    /// Have the owner send another conversation than the usual one there.
    pub fn select_in(&self, conversation: &'static str, name: &str) {
        self.took(conversation, What::Select(name.into()));
    }

    /// Have the owner go back to what they wrote as the message `number`, the first being zero.
    pub fn go_back_to(&self, number: usize) {
        self.took("chat", What::GoBackTo(number));
    }

    /// Have the owner ask for the takeover of the Session `name`.
    pub fn take_over(&self, name: &str) {
        self.took("chat", What::TakeOver(name.into()));
    }

    /// Have the owner stop the work going on in the conversation.
    pub fn cancel(&self) {
        self.took("chat", What::Cancel);
    }

    /// Have the owner let everyone in `group` ask.
    pub fn open_to_everyone(&self, group: &'static str) {
        self.took(group, What::OpenToEveryone);
    }

    /// Have a member of `group` who is not the owner ask `text` there.
    pub fn ask_in(&self, group: &'static str, text: &str) {
        self.took(group, What::Asked(text.into()));
    }

    fn took(&self, conversation: &'static str, what: What) {
        let wrote = Wrote { conversation, what };
        self.0.send_modify(|state| state.written.push(wrote));
    }

    /// How many messages the owner has written.
    pub fn written(&self) -> usize {
        self.0.borrow().written.len()
    }

    /// How many requests nodes have sent it.
    pub fn requests(&self) -> usize {
        self.0.borrow().requests.len()
    }

    /// How often nodes had it show that the Agent is working.
    pub fn signs(&self) -> usize {
        self.0.borrow().signs
    }

    /// Whether it still has something that no node read on after.
    pub fn keeps_anything(&self) -> bool {
        self.0.borrow().keeps_anything()
    }

    /// What the owner was shown, in order.
    pub fn shown(&self) -> Vec<String> {
        let state = self.0.borrow();
        let shown = state.requests.iter().filter_map(|(_, text)| text.clone());
        shown.collect()
    }

    /// What the owner was shown but for what Enco said itself, which names a Session or a node.
    pub fn answers(&self) -> Vec<String> {
        let mut shown = self.shown();
        shown.retain(|text| !text.contains('`'));
        shown
    }

    /// Which nodes spoke for the account, in turn.
    pub fn speakers(&self) -> Vec<&'static str> {
        let mut speakers: Vec<_> = self.0.borrow().requests.iter().map(|(by, _)| *by).collect();
        speakers.dedup();
        speakers
    }

    /// Have the service answer `node` no more, or again.
    pub fn answer(&self, node: &'static str, answers: bool) {
        self.0.send_modify(|state| {
            if answers {
                state.unreachable.remove(node);
            } else {
                state.unreachable.insert(node);
            }
        });
    }

    /// Have the service tell `node` which account it has and answer it nothing else, or answer it
    /// again.
    pub fn bar(&self, node: &'static str, barred: bool) {
        self.0.send_modify(|state| {
            if barred {
                state.barred.insert(node);
            } else {
                state.barred.remove(node);
            }
        });
    }

    /// Have what the service answers be lost from now on once it has shown something, or arrive
    /// again: whoever sent that does not know whether it was shown.
    pub fn go_unheard(&self, unheard: bool) {
        self.0.send_modify(|state| state.unheard = unheard);
    }

    pub fn be_slow(&self) {
        self.0.send_modify(|state| state.slow = true);
    }

    /// Wait until the owner was shown `text`.
    pub async fn until_shown(&self, text: &str) {
        self.until(|state| {
            state
                .requests
                .iter()
                .any(|(_, shown)| shown.as_deref() == Some(text))
        })
        .await;
    }

    /// Wait until the owner was told of `what`, a Session's name or a command.
    pub async fn until_told_of(&self, what: &str) {
        self.until(|state| {
            let mut shown = state
                .requests
                .iter()
                .filter_map(|(_, shown)| shown.as_ref());
            shown.any(|shown| shown.contains(&format!("`{what}`")))
        })
        .await;
    }

    /// Wait until `node` has shown the owner something.
    pub async fn until_shows(&self, node: &'static str) {
        self.until(|state| {
            let mut requests = state.requests.iter();
            requests.any(|(by, shown)| *by == node && shown.is_some())
        })
        .await;
    }

    /// Wait until a node read on after all that the owner wrote.
    pub async fn until_all_read(&self) {
        self.until(|state| !state.keeps_anything()).await;
    }

    /// Wait until `node` was the last to speak for the account.
    pub async fn until_speaks(&self, node: &'static str) {
        self.until(|state| state.requests.last().is_some_and(|(by, _)| *by == node))
            .await;
    }

    async fn until(&self, reached: impl Fn(&State) -> bool) {
        let mut state = self.0.subscribe();
        let reached = state.wait_for(reached);
        tokio::time::timeout(Duration::from_mins(20), reached)
            .await
            .unwrap()
            .unwrap();
    }

    /// Take a request of `node`; fails while the service does not answer it.
    fn ask(&self, node: &'static str, shows: Option<&str>) -> Result<(), Fault> {
        if !self.0.borrow().serves(node) {
            return Err(supervisor::refused());
        }
        let shows = shows.map(str::to_owned);
        self.0
            .send_modify(|state| state.requests.push((node, shows)));
        Ok(())
    }
}

/// The account as `node` reaches it over the service.
#[derive(Clone)]
pub struct Bot {
    pub node: &'static str,
    pub service: Service,
}

#[async_trait]
impl enco_kernel::Channel for Bot {
    async fn identify(
        &self,
        _: &ChannelSettings,
        _: CodeRef,
        _: Arc<dyn Store>,
    ) -> Result<Arc<dyn IdentifiedChannel>, ChannelCallError> {
        if self.service.0.borrow().unreachable.contains(self.node) {
            return Err(supervisor::refused().into());
        }
        Ok(Arc::new(self.clone()))
    }
}

impl IdentifiedChannel for Bot {
    fn identity(&self) -> Identity {
        Identity {
            protocol: "service".into(),
            account: "bot".into(),
            facts: Value::Null,
        }
    }
    fn connect(&self, hold: Arc<dyn ChannelHold>) -> Arc<dyn Adapter> {
        Arc::new(Speaking {
            bot: self.clone(),
            hold,
        })
    }
}

/// The connection of `bot`, which sends every request only as its hold lets it.
struct Speaking {
    bot: Bot,
    hold: Arc<dyn ChannelHold>,
}

impl Speaking {
    async fn ask(&self, shows: Option<&str>) -> Result<(), ChannelCallError> {
        self.hold.may_send().await?;
        Ok(self.bot.service.ask(self.bot.node, shows)?)
    }

    /// The next messages after the first `read`, each with its number. The service lets go of those
    /// first ones, and has no more what it let go of before.
    async fn news(&self, read: usize) -> Result<Vec<(usize, Wrote)>, ChannelCallError> {
        let Bot { node, service } = &self.bot;
        if service.0.borrow().barred.contains(node) {
            // It is asked again and again for as long.
            tokio::time::sleep(enco_kernel::CHANNEL_UNANSWERED_MAX).await;
        }
        self.ask(None).await?;
        service
            .0
            .send_modify(|state| state.let_go = state.let_go.max(read));
        let read = service.0.borrow().let_go;
        let mut state = service.0.subscribe();
        let more = state.wait_for(|state| state.written.len() > read || !state.serves(node));
        // It answers when nothing comes for a while, too.
        let more = tokio::time::timeout(Duration::from_secs(20), more).await;
        let more = more.map_or(Vec::new(), |state| {
            let written = state.unwrap().written.clone().into_iter();
            written.enumerate().skip(read).collect()
        });
        Ok(more)
    }
}

#[async_trait]
impl Adapter for Speaking {
    fn pacing(&self) -> Option<enco_kernel::ChannelPacingGap> {
        None
    }
    async fn receive(
        &self,
        protocol: Option<Value>,
        readings: mpsc::UnboundedSender<ChannelReading>,
        stop: CancellationToken,
    ) -> Result<(), ChannelCallError> {
        let mut read = protocol.map_or(0, |read| read.as_u64().unwrap() as usize);
        loop {
            let news = tokio::select! {
                () = stop.cancelled() => return Ok(()),
                news = async {
                    self.hold.may_send().await?;
                    tokio::select! {
                        news = self.news(read) => news,
                        () = self.hold.suspended() => Ok(Vec::new()),
                    }
                } => news?,
            };
            read = news.last().map_or(read, |(at, _)| at + 1);
            let messages = news.into_iter().map(|(at, wrote)| {
                let in_group = matches!(wrote.what, What::OpenToEveryone | What::Asked(_));
                let by_a_member = matches!(wrote.what, What::Asked(_));
                let (action, reply_to) = match wrote.what {
                    What::Message(text) | What::Asked(text) => (Action::Message(text.into()), None),
                    What::Select(name) => (Action::SelectSession(name), None),
                    What::GoBackTo(number) => (Action::Backtrack, Some(number.to_string())),
                    What::TakeOver(name) => (Action::Takeover(Some(name)), None),
                    What::Cancel => (Action::Cancel, None),
                    What::OpenToEveryone => (Action::Everyone(Some(true)), None),
                };
                let mut update = update(u32::try_from(at).unwrap(), action);
                update.input.reply_to = reply_to;
                update.input.conversation = wrote.conversation.into();
                update.input.direct = !in_group;
                if by_a_member {
                    update.input.sender = Some("member".into());
                }
                ChannelMessage {
                    key: at.to_string(),
                    origin: update.origin,
                    input: update.input,
                }
            });
            let messages = messages.collect();
            let (accepted, done) = oneshot::channel();
            let (confirmed, acknowledged) = oneshot::channel();
            confirmed.send(()).unwrap();
            let batch = ChannelReading::Batch {
                messages,
                protocol: Some(json!(read)),
                accepted: Some(accepted),
                acknowledged,
            };
            readings.send(batch).unwrap();
            tokio::select! {
                biased;
                () = stop.cancelled() => return Ok(()),
                _ = done => {}
            }
        }
    }
    async fn fetch_file(&self, locator: &str) -> Result<Fetched<Vec<u8>>, ChannelCallError> {
        self.ask(None).await?;
        Ok(fetched(Ok(locator.as_bytes().to_vec())))
    }
    async fn fetch_quote(
        &self,
        _: &str,
    ) -> Result<Fetched<Vec<ChannelQuotedMessage>>, ChannelCallError> {
        Ok(fetched(Err("no quotes")))
    }
    async fn fetch_conversation_name(&self, _: &str) -> Result<Fetched<String>, ChannelCallError> {
        Ok(fetched(Err("no names")))
    }
    async fn split(
        &self,
        message: Outgoing<FileData>,
    ) -> Result<Vec<Outgoing<FileData>>, ChannelCallError> {
        let lines = message.text.lines().map(|line| Outgoing {
            text: line.into(),
            file: None,
        });
        Ok(lines.collect())
    }
    async fn send(
        &self,
        _: &str,
        message: &Outgoing<FileData>,
    ) -> Result<ChannelSent, ChannelCallError> {
        self.ask(Some(&message.text)).await?;
        let (slow, unheard) = {
            let state = self.bot.service.0.borrow();
            (state.slow, state.unheard)
        };
        if slow {
            tokio::time::sleep(SLOWLY).await;
        }
        if unheard {
            let fault = Fault {
                unknown: true,
                ..supervisor::refused()
            };
            return Err(fault.into());
        }
        Ok(ChannelSent {
            message: None,
            origin: origin(),
        })
    }
    async fn commands(&self, _: &[ChannelCommand]) -> Result<(), ChannelCallError> {
        Ok(())
    }
    async fn respond(&self, _: &str, _: Option<&str>) -> Result<(), ChannelCallError> {
        Ok(())
    }
    async fn activity(
        &self,
        _: &str,
        _: Option<&str>,
        _: &ChannelActivityUpdate,
    ) -> Result<Option<String>, ChannelCallError> {
        Ok(None)
    }
    async fn presence(&self, _: &str) -> Result<(), ChannelCallError> {
        self.bot.service.0.send_modify(|state| state.signs += 1);
        Ok(())
    }
    async fn open_conversation(
        &self,
        _: &str,
        _: &[String],
    ) -> Result<Option<String>, ChannelCallError> {
        Ok(None)
    }
    async fn close_conversation(&self, _: &str) -> Result<(), ChannelCallError> {
        Ok(())
    }
}
