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
    assert_eq!(
        notice.text,
        "\
You ran `shell_exec` (`./deploy.sh`): ok
You replied: \"Deployed.\"
The owner wrote: \"Update the README too.\"
You ran `session_send` (`docs`, `Update the README too`): ok
The owner set your profile to `deep`.

Your child Session `docs`, which you created there and which does not exist any more:
- You wrote to it: \"Update the README too\"
- It ran `fs_write` (`README.md`): outcome unknown
- It ran `shell_exec` (`cat LICENSE`): failed: no such file

Your child Session `research`:
- The owner archived it.

Still unread there:
- The owner wrote to `docs`: \"Mention the new flag.\"

All of it as it was recorded: $ENCO_HOME/.data/blobs/ab/abc"
    );
}

/// A node that only started again wrote that it was cut off, which the Log says where the tree went
/// on as well: there is nothing to tell.
#[test]
fn a_call_that_another_node_ran_is_told_with_that_node() {
    let (address, plan) = plan(&[("shell_exec", &["command"])]);
    let clean = call(
        "shell_exec",
        serde_json::json!({"command": "make clean", "node": "mac"}),
    );
    let mac = NodeRef {
        id: NodeId::new(),
        name: "mac".parse().unwrap(),
    };
    let mut main = Log(vec![]);
    main.reply(address, "", std::slice::from_ref(&clean))
        .start_by(&clean, Executor::Remote { node: mac })
        .settle(&clean, Settlement::Ok);
    let part = ForkPart {
        session: "main".parse().unwrap(),
        created: false,
        archived: false,
        round: vec![],
        entries: main.0,
    };
    let plans = HashMap::from([(address, plan)]);
    let notice = fork_notice(&[part], &[], &plans, record(), "record.jsonl").unwrap();
    let told = "You ran `shell_exec` (`make clean`) on `mac`: ok";
    assert!(notice.text.starts_with(told), "{}", notice.text);
}

#[test]
fn a_command_left_running_is_told_as_such_and_so_is_its_end() {
    let (address, plan) = plan(&[("shell_exec", &["command"])]);
    let build = call("shell_exec", serde_json::json!({"command": "make"}));
    let background = BackgroundCommand {
        node: NodeRef {
            id: NodeId::new(),
            name: "mac".parse().unwrap(),
        },
        line: "make".into(),
        started_at: DateTime::UNIX_EPOCH,
        output_file: "make.out".into(),
    };
    let ended = Event {
        id: EventId::of_background_command_end(build.id),
        session: SessionId::new(),
        source: EventSource::Enco,
        body: EventBody::BackgroundCommandEnded(BackgroundCommandEnded {
            call: build.id,
            command: background.clone(),
            end: BackgroundCommandEnd::Exited { code: Some(2) },
            output: "no rule".into(),
        }),
        received_at: DateTime::UNIX_EPOCH,
    };
    let mut main = Log(vec![]);
    main.reply(address, "", std::slice::from_ref(&build))
        .start(&build)
        .settle(&build, Settlement::Ok);
    let Some(EntryBody::ToolCallSettled { result, .. }) =
        main.0.last_mut().map(|entry| &mut entry.body)
    else {
        panic!("the call settled last");
    };
    result.background = Some(background);
    main.take(ended);
    let part = ForkPart {
        session: "main".parse().unwrap(),
        created: false,
        archived: false,
        round: vec![],
        entries: main.0,
    };
    let plans = HashMap::from([(address, plan)]);
    let notice = fork_notice(&[part], &[], &plans, record(), "record.jsonl").unwrap();
    let told = "You ran `shell_exec` (`make`): still running then\nEnco told you that your command `make` ended with exit code 2.\n";
    assert!(notice.text.starts_with(told), "{}", notice.text);
}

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
        log.take(said(&format!("{number} {long}")));
    }
    let part = ForkPart {
        session: "main".parse().unwrap(),
        created: false,
        archived: false,
        round: vec![],
        entries: log.0,
    };
    let notice = fork_notice(&[part], &[], &HashMap::new(), record(), "there").unwrap();
    let told = notice.text.matches("The owner wrote").count();
    assert!(told < 100 && notice.text.len() < 2 * FORK_TEXT_BYTES);
    let skipped = 100 - told;
    assert!(notice.text.starts_with(&format!(
        "The first {skipped} things are only in the file named at the end.\n\nThe owner wrote: \"{skipped} word"
    )));
    assert!(notice.text.contains("\"99 word"));
    assert!(!notice.by_children);
}
