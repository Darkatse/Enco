//! What the root reads of what a node had done, rendered whole.
use super::*;

/// The entries of one Log, each at the next position.
struct Log(Vec<Entry>);

impl Log {
    fn write(&mut self, body: EntryBody) -> &mut Self {
        let seq = Seq(self.0.len() as u64 + 1);
        self.0.push(Entry {
            pos: LogPos {
                epoch: Epoch(1),
                seq,
            },
            at: DateTime::UNIX_EPOCH,
            body,
        });
        self
    }

    fn take(&mut self, event: Event) -> &mut Self {
        self.write(EntryBody::EventConsumed { event })
    }

    /// A reply that says `text` and asks for `calls`, made from the plan at `plan`.
    fn reply(&mut self, plan: ContentHash, text: &str, calls: &[ToolCall]) -> &mut Self {
        let attempt = AttemptId::new();
        let code = CodeRef {
            plugin: PluginId::new(),
            code: PluginCode::Factory { artifact: plan },
        };
        let parts = [Part::Text { text: text.into() }].into_iter();
        let parts = parts.chain(calls.iter().cloned().map(Part::ToolCall));
        self.write(EntryBody::AttemptStarted {
            round: RoundId::new(),
            attempt,
            purpose: AttemptPurpose::Reply,
            plan,
            composer: code,
            provider: code,
            settings: ProviderSettings {
                base_url: "https://model.example".parse().unwrap(),
                model: "model".into(),
                secret: None,
                options: serde_json::json!({}),
            },
        });
        self.write(EntryBody::AttemptSettled {
            attempt,
            result: AttemptResult::Completed {
                message: Message {
                    role: Role::Assistant,
                    parts: parts.collect(),
                },
                usage: Usage {
                    input_tokens: 1,
                    output_tokens: 1,
                    cached_input_tokens: None,
                },
                stop: StopReason::EndTurn,
            },
            origin: None,
        })
    }

    fn start(&mut self, call: &ToolCall) -> &mut Self {
        let code = ToolCode::Native(NativeCode {
            name: "host".into(),
            version: "1".into(),
        });
        self.start_by(call, Executor::Local { code })
    }

    fn start_by(&mut self, call: &ToolCall, executor: Executor) -> &mut Self {
        self.write(EntryBody::ToolCallStarted {
            round: RoundId::new(),
            call: call.id,
            tool: call.name.clone(),
            executor,
            effect: Effect::SideEffect,
        })
    }

    fn settle(&mut self, call: &ToolCall, outcome: Settlement) -> &mut Self {
        self.write(EntryBody::ToolCallSettled {
            call: call.id,
            result: StoredOutcome {
                outcome,
                content: "result".into(),
                full: None,
                images: vec![],
                outgoing: None,
                background: None,
            },
            action: None,
        })
    }

    fn end_round(&mut self, end: RoundEnd) -> &mut Self {
        let round = RoundId::new();
        self.write(EntryBody::RoundEnded { round, end })
    }
}

fn call(name: &str, arguments: serde_json::Value) -> ToolCall {
    ToolCall {
        id: CallId::new(),
        provider_id: String::new(),
        name: name.into(),
        arguments: arguments.to_string(),
    }
}

/// A plan that disclosed each of `tools` with the arguments it requires, by its address.
fn plan(tools: &[(&str, &[&str])]) -> (ContentHash, ContextPlan) {
    let tools = tools.iter().map(|(name, required)| DisclosedTool {
        name: (*name).into(),
        description: String::new(),
        input_schema: serde_json::json!({ "required": required }),
        effect: Effect::SideEffect,
    });
    let plan = ContextPlan {
        items: vec![],
        tools: tools.collect(),
        max_output_tokens: std::num::NonZeroU32::MIN,
        omitted: vec![],
    };
    (plan.hash().unwrap(), plan)
}

fn event(source: EventSource, body: EventBody) -> Event {
    Event {
        id: EventId::new(),
        session: SessionId::new(),
        source,
        body,
        received_at: DateTime::UNIX_EPOCH,
    }
}

fn said(text: &str) -> Event {
    let body = EventBody::UserMessage {
        text: text.into(),
        attachments: vec![],
        unviewable: vec![],
        earlier: vec![],
        quote: None,
    };
    event(EventSource::Cli, body)
}

fn asked(text: &str) -> Event {
    let message = Outgoing {
        text: text.into(),
        file: None,
    };
    event(EventSource::Parent, EventBody::SessionMessage(message))
}

/// The record of a fork whose items name nothing.
fn record() -> ForkRecord {
    ForkRecord {
        items: ContentHash::of(b"items"),
        named: vec![],
    }
}

fn failed(code: &str, message: &str) -> Failure {
    Failure {
        code: code.into(),
        message: message.into(),
        retryable: false,
    }
}

/// Each of `things` is in `text`, after the one before it.
fn assert_in_order(text: &str, things: &[&str]) {
    let mut rest = text;
    for thing in things {
        let Some((_, after)) = rest.split_once(thing) else {
            panic!("{thing} is not in its place: {text}");
        };
        rest = after;
    }
}

/// The root of a deployment goes on for a while: a call that had started comes to its result, the
/// owner writes and changes its profile, and it has a new child write something down.
#[test]
fn the_notice_tells_the_root_what_it_did_in_order_and_each_child_in_a_part_of_its_own() {
    let (address, plan) = plan(&[
        ("shell_exec", &["command"]),
        ("session_send", &["to", "text"]),
        ("fs_write", &["path"]),
    ]);
    let plans = HashMap::from([(address, plan)]);
    let deploy = call(
        "shell_exec",
        serde_json::json!({"command": "./deploy.sh", "background": true}),
    );
    let mut round = Log(vec![]);
    let round = round.reply(address, "", std::slice::from_ref(&deploy));
    let round = std::mem::take(&mut round.start(&deploy).0);

    let ask = serde_json::json!({"to": "docs", "text": "Update the README too"});
    let ask = call("session_send", ask);
    let refused = call("fs_write", serde_json::json!({"path": "/etc/hosts"}));
    let mut main = Log(vec![]);
    let profile = "deep".parse().unwrap();
    main.settle(&deploy, Settlement::Ok)
        .end_round(RoundEnd::ToolsSettled)
        .reply(address, "Deployed.", &[])
        .end_round(RoundEnd::Replied)
        .take(said("Update the README\ntoo."))
        .reply(address, "On it.", &[ask.clone(), refused.clone()])
        .start(&ask)
        .settle(&ask, Settlement::Ok)
        .settle(
            &refused,
            Settlement::Failed {
                failure: failed(code::TOOL_INVALID_ARGUMENTS, "never ran"),
            },
        )
        .end_round(RoundEnd::ToolsSettled)
        .take(event(EventSource::Cli, EventBody::SetProfile { profile }));

    let write = call("fs_write", serde_json::json!({"path": "README.md"}));
    let read = call("shell_exec", serde_json::json!({"command": "cat LICENSE"}));
    let mut docs = Log(vec![]);
    docs.take(asked("Update the README too"))
        .reply(address, "", &[write.clone(), read.clone()])
        .start(&write)
        .start(&read)
        .settle(
            &read,
            Settlement::Failed {
                failure: failed(code::TOOL_FAILED, "no such file"),
            },
        )
        .settle(
            &write,
            Settlement::Unknown {
                failure: failed(code::INTERRUPTED, "interrupted"),
            },
        );
    let docs_name: SessionName = "main/docs".parse().unwrap();
    let parts = [
        ForkPart {
            session: "main".parse().unwrap(),
            created: false,
            archived: false,
            round,
            entries: main.0,
        },
        ForkPart {
            session: docs_name.clone(),
            created: true,
            archived: false,
            round: vec![],
            entries: docs.0,
        },
        ForkPart {
            session: "main/research".parse().unwrap(),
            created: false,
            archived: true,
            round: vec![],
            entries: vec![],
        },
    ];
    let unread = [(docs_name, said("Mention the new flag."))];
    let path = "$ENCO_HOME/.data/blobs/ab/abc";
    let notice = fork_notice(&parts, &unread, &plans, record(), path).unwrap();
    assert!(notice.by_children);
    // The children come after all the root did.
    let told = [
        "./deploy.sh",
        "Deployed.",
        "Update the README too.",
        "session_send",
        "`deep`",
        "`docs`",
        "README.md",
        "cat LICENSE",
        "no such file",
        "`research`",
        "Mention the new flag.",
        path,
    ];
    assert_in_order(&notice.text, &told);
}

/// A node that only started again wrote that it was cut off, which the Log says where the tree went
/// on as well: there is nothing to tell.
#[test]
fn a_restart_alone_is_nothing_to_tell() {
    let (address, plan) = plan(&[]);
    let started = call("shell_exec", serde_json::json!({}));
    let waiting = call("shell_exec", serde_json::json!({}));
    let mut round = Log(vec![]);
    let round = round.reply(address, "", &[started.clone(), waiting.clone()]);
    let round = std::mem::take(&mut round.start(&started).0);
    let mut closed = Log(vec![]);
    let cut_off = |code: &str| failed(code, "cut off");
    let unknown = Settlement::Unknown {
        failure: cut_off(code::INTERRUPTED),
    };
    let not_run = Settlement::Failed {
        failure: cut_off(code::NOT_DISPATCHED),
    };
    closed
        .settle(&started, unknown)
        .settle(&waiting, not_run)
        .end_round(RoundEnd::Interrupted)
        .write(EntryBody::RunEnded {
            run: RunId::new(),
            end: RunEnd::Interrupted,
        });
    let part = ForkPart {
        session: "main".parse().unwrap(),
        created: false,
        archived: false,
        round,
        entries: closed.0,
    };
    let plans = HashMap::from([(address, plan)]);
    let notice = fork_notice(&[part], &[], &plans, record(), "there");
    assert_eq!(notice, None);
}

/// A notice that would be too long keeps the last things and says how many it does not tell.
#[test]
fn a_long_notice_keeps_the_last_things() {
    let mut log = Log(vec![]);
    let long = "word ".repeat(50);
    for number in 0..100 {
        log.take(said(&format!("<{number}> {long}")));
    }
    let part = ForkPart {
        session: "main".parse().unwrap(),
        created: false,
        archived: false,
        round: vec![],
        entries: log.0,
    };
    let notice = fork_notice(&[part], &[], &HashMap::new(), record(), "there").unwrap();
    assert!(notice.text.len() < 2 * FORK_TEXT_BYTES);
    let is_told = |number: &usize| notice.text.contains(&format!("<{number}>"));
    let told: Vec<_> = (0..100).filter(is_told).collect();
    let skipped = told[0];
    assert!(skipped > 0 && told.iter().copied().eq(skipped..100));
    let (before, _) = notice.text.split_once(&format!("<{skipped}>")).unwrap();
    assert!(before.contains(&skipped.to_string()), "{before}");
    assert!(!notice.by_children);
}
