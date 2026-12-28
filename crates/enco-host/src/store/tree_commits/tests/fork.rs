//! A tree that is taken over: the node that held it goes on for a while, hears of it, and is a copy
//! of the tree's one line again.
use super::*;

/// A command that has `to` take the tree of `root` over, in its hold `held`.
fn take_over(root: SessionId, held: u64, to: NodeId) -> Command {
    Command {
        id: CommandId::new(),
        body: CommandBody::ChangeHolder {
            root,
            held: Epoch(held),
            to,
            cause: HolderChangeCause::Takeover {
                by: TakeoverBy::Owner,
            },
        },
    }
}

/// Nodes of one Space, the first of which holds a tree.
fn nodes<const N: usize>() -> ([Node; N], SessionId) {
    let mut nodes: [Node; N] = std::array::from_fn(|_| Node::new());
    let (root, listed) = create(nodes[0].id);
    let founded = Command::found(member(nodes[0].id, "node-0"));
    let joined = nodes.iter().enumerate().skip(1);
    let joined = joined.map(|(index, node)| Command {
        id: CommandId::new(),
        body: CommandBody::Join {
            member: member(node.id, &format!("node-{index}")),
            secrets: Default::default(),
        },
    });
    let commands: Vec<_> = [founded]
        .into_iter()
        .chain(joined)
        .chain([listed])
        .collect();
    for node in &mut nodes {
        node.root = root;
        for command in &commands {
            node.decide(command);
        }
    }
    (nodes, root)
}

/// The owner's message for `session`.
fn message(session: SessionId, text: &str) -> Event {
    Event {
        id: EventId::new(),
        session,
        source: EventSource::Cli,
        body: EventBody::UserMessage {
            text: text.into(),
            attachments: vec![],
            unviewable: vec![],
            earlier: vec![],
            quote: None,
        },
        received_at: Utc::now(),
    }
}

fn accept(node: &mut Node, event: &Event) -> Accepted {
    let accepted = accept::accept(&mut node.database, std::slice::from_ref(event), None);
    accepted.unwrap()[0]
}

/// The inputs that wait at `node` for the tree of `root`.
fn waiting(node: &Node, root: SessionId) -> Vec<Event> {
    let waiting = accept::waiting_inputs(node.connection(), root, None, None).unwrap();
    waiting.into_iter().map(|(_, event)| event).collect()
}

/// The node that held the tree and the one that took it over both go on from the same commit: they
/// change Sessions, make schedules, create children under the same names and archive them, and take
/// the same input. Once the first hears of the takeover, its rows at each commit are those the
/// second had after it, as if it had never written anything of its own.
#[test]
fn a_node_that_cut_its_fork_has_the_rows_of_the_one_that_took_the_tree_over() {
    let play = |seed| {
        let mut rng = StdRng::seed_from_u64(seed);
        let (mut nodes, root) = nodes();
        let [before, after] = &mut nodes;
        for _ in 0..rng.random_range(0..STEPS / 2) {
            act(before, &mut rng);
        }
        while after.follow(before, root) {}
        let taken = take_over(root, 1, after.id);
        after.decide(&taken);
        let both = message(root, "to whoever holds it");
        for node in [&mut *before, &mut *after] {
            node.made.clear();
            for _ in 0..STEPS / 2 {
                act(node, &mut rng);
            }
            accept(node, &both);
            let event = both.clone();
            node.append(root, EntryBody::EventConsumed { event });
        }
        before.decide(&taken);
        for (commit, made) in after.made.iter().enumerate() {
            assert!(before.follow(after, root));
            assert!(before.rows(root) == *made, "seed {seed}, commit {commit}");
        }
        assert!(!before.follow(after, root));
        assert_eq!(before.sessions(), after.sessions(), "seed {seed}");
        let sessions = sessions::node_sessions(before.connection()).unwrap();
        assert_eq!(violations(&before.record, before.id, &sessions), []);
    };
    std::thread::scope(|scope| {
        for seed in 0..SEEDS {
            scope.spawn(move || play(seed));
        }
    });
}

/// The tree is taken over by a node that wrote and told no one, and then taken back by the first,
/// which goes on from what it had done itself. The node in between has commits of its own under the
/// numbers of the first's: it lets go of all of them, and every node has the same line.
#[test]
fn a_tree_taken_over_twice_in_a_row_is_one_line_everywhere() {
    let (mut nodes, root) = nodes();
    let write = |node: &mut Node, count: usize| {
        for number in 0..count {
            let profile = format!("profile-{number}").parse().unwrap();
            node.consume(root, EventBody::SetProfile { profile });
        }
    };
    let [mac, vps, homelab] = &mut nodes;
    write(mac, 4);
    for copy in [&mut *vps, &mut *homelab] {
        while copy.follow(mac, root) {}
    }
    write(mac, 5);
    let first = take_over(root, 1, homelab.id);
    homelab.decide(&first);
    write(homelab, 10);
    // It has not heard of the takeover, and might itself hold the tree in between.
    assert!(!vps.follow(homelab, root));

    // It hears of the takeover, and not of what was written after it.
    mac.decide(&first);
    let second = take_over(root, 2, mac.id);
    mac.decide(&second);
    write(mac, 2);
    for node in [&mut *vps, &mut *homelab] {
        node.decide(&first);
        node.decide(&second);
        while node.follow(mac, root) {}
        assert!(node.rows(root) == mac.rows(root));
    }
    let numbers = mac.rows(root)[3].len();
    assert_eq!(numbers, 4 + 5 + 2);
}

/// What still waits at the node that held the tree waits on, after the notice of what it had done,
/// but for what is about something only that node had: a message for a Session created there, one
/// from it, a way back to an entry there, a reminder set there, and the halt of an archive recorded
/// there. The fork has all of these but the halt, to be told of. Whoever read of the entry before
/// it was cut and asks to go back to it after that is refused.
#[test]
fn inputs_that_point_into_a_fork_go_with_it_and_the_others_come_after_its_notice() {
    let (mut nodes, root) = nodes();
    let [before, after] = &mut nodes;
    let main = sessions::recorded(before.connection(), root).unwrap();
    let [shared, own] = [ScheduleId::new(), ScheduleId::new()];
    before.append(root, created(&main, "research").unwrap());
    before.append(root, scheduled(shared));
    while after.follow(before, root) {}
    before.append(root, scheduled(own));
    before.append(root, created(&main, "docs").unwrap());
    let by_name = |node: &Node, name: &str| {
        let session = sessions::named(node.connection(), name).unwrap();
        session.unwrap()
    };
    let docs = by_name(before, "main/docs");
    let research = by_name(before, "main/research");
    let there = log::log_before(before.connection(), root, None, 1).unwrap();
    let report = Event {
        source: EventSource::Child(docs.reference()),
        ..message(root, "done")
    };
    let back = Event {
        body: EventBody::Backtrack {
            to: Some(there[0].pos),
        },
        ..message(root, "")
    };
    let due = |schedule| Event {
        source: EventSource::Scheduler,
        body: EventBody::Reminder {
            schedule,
            due_at: Utc::now(),
            skipped: 0,
            text: "look again".into(),
        },
        ..message(root, "")
    };
    before.archive(&research);
    let (kept, also_kept) = (message(root, "go on"), due(shared));
    let gone = [message(docs.id, "mention the flag"), report, back, due(own)];
    for event in [&kept].into_iter().chain(&gone).chain([&also_kept]) {
        assert_eq!(accept(before, event), Accepted::New);
    }

    let taken = take_over(root, 1, after.id);
    for node in [&mut *before, &mut *after] {
        node.decide(&taken);
    }
    let profile = ProfileName::default();
    after.consume(root, EventBody::SetProfile { profile });
    let told = next(after.connection(), before.end(root)).unwrap().unwrap();
    let fork = forks::find(before.connection(), root, told.previous);
    assert_eq!(fork.unwrap().unwrap().unread, gone);
    let notice = message(root, "what was done");
    before.hear(root, &told, Some(notice.clone()));

    assert_eq!(waiting(before, root), [notice, kept, also_kept]);
    assert!(
        sessions::named(before.connection(), "main/docs")
            .unwrap()
            .is_none()
    );
    let research = by_name(before, "main/research");
    assert!(research.archived_at.is_none());
    let halt = Archive {
        top: research.reference(),
        by: None,
        at: Utc::now(),
    };
    let halt = halt.halt(research.id);
    assert_eq!(accept(before, &halt), Accepted::NotArchived);
    let [_, _, back, _] = &gone;
    assert_eq!(accept(before, back), Accepted::NothingToGoBackTo);
    assert!(before.rows(root) == after.rows(root));
}
