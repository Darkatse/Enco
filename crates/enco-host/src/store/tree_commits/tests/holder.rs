//! What the holder of a tree alone does in it, and what goes over to the next.
use super::*;

/// A command that gives the tree of `root`, in its hold `held`, to `to`.
fn change_holder(root: SessionId, held: u64, to: NodeId) -> Command {
    Command {
        id: CommandId::new(),
        body: CommandBody::ChangeHolder {
            root,
            held: Epoch(held),
            to,
            cause: HolderChangeCause::Roam { by: None },
        },
    }
}

/// A tree goes to a node whose copy is level and on from there under the same numbers, and the node
/// it left takes what follows as any copy does. Neither writes to the tree while the other holds
/// it.
#[test]
fn a_tree_that_changed_its_holder_goes_on_from_the_same_number() {
    let mut rng = StdRng::seed_from_u64(7);
    let (mut holder, mut copy) = (Node::new(), Node::new());
    let (root, listed) = create(holder.id);
    for command in members(&holder, &copy).into_iter().chain([listed]) {
        holder.decide(&command);
        copy.decide(&command);
    }
    (holder.root, copy.root) = (root, root);
    for held in 1..=3 {
        for _ in 0..STEPS / 4 {
            act(&mut holder, &mut rng);
        }
        while last(copy.connection(), root).unwrap() != last(holder.connection(), root).unwrap() {
            take_next(&mut copy, &holder, root);
        }
        assert!(copy.rows(root) == holder.rows(root), "hold {held}");
        let refused = |node: &mut Node| {
            let row = sessions::recorded(node.connection(), root).unwrap();
            let tx = node.database.session_transaction().unwrap();
            let next = next_as_holder(&tx, &row, row.binding.epoch, &node.lease);
            matches!(next, Err(StoreError::Fenced { .. }))
        };
        assert!(refused(&mut copy) && !refused(&mut holder));
        let changed = change_holder(root, held, copy.id);
        holder.decide(&changed);
        assert!(refused(&mut holder), "it holds the tree no more");
        copy.decide(&changed);
        std::mem::swap(&mut holder, &mut copy);
    }
    let numbers = holder
        .connection()
        .prepare("SELECT number FROM tree_commits ORDER BY number");
    let numbers: Vec<u64> = numbers
        .unwrap()
        .query_map([], |row| rows::unsigned(row, 0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(numbers.iter().copied().eq(1..=numbers.len() as u64));
}

/// The owner's halt of `session` and every Session under it.
fn halt_of(session: &SessionRecord) -> Event {
    Event {
        id: EventId::new(),
        session: session.id,
        source: EventSource::Cli,
        body: EventBody::Halt(Halt {
            root: session.reference(),
            by: None,
        }),
        received_at: Utc::now(),
    }
}

/// A halt accepted where the tree is not held goes to the top of its subtree alone. The node that
/// holds the tree gives it to every Session under the top as it accepts it, also to one the other
/// node has not heard of, and once however often it is handed over.
#[test]
fn a_halt_is_passed_down_only_where_the_tree_is_held() {
    let (mut holder, mut copy) = (Node::new(), Node::new());
    let (root, listed) = create(holder.id);
    for command in members(&holder, &copy).into_iter().chain([listed]) {
        holder.decide(&command);
        copy.decide(&command);
    }
    holder.root = root;
    let main = sessions::recorded(holder.connection(), root).unwrap();
    holder.append(root, created(&main, "left").unwrap());
    take_next(&mut copy, &holder, root);
    holder.append(root, created(&main, "right").unwrap());

    let halt = halt_of(&main);
    let accept = |node: &mut Node| {
        let accepted = accept::accept(&mut node.database, std::slice::from_ref(&halt), None);
        accepted.unwrap()[0]
    };
    let halted = |node: &Node| subtree::halted(node.connection(), root, halt.id).unwrap();
    assert_eq!(accept(&mut copy), Accepted::New);
    assert_eq!(halted(&copy), [main.reference()]);
    let waiting =
        |node: &Node| accept::waiting_inputs(node.connection(), root, None, None).unwrap();
    assert_eq!(waiting(&copy), [(1, halt.clone())]);
    for accepted in [Accepted::New, Accepted::Duplicate] {
        assert_eq!(accept(&mut holder), accepted);
        let tree = holder.sessions();
        assert_eq!(halted(&holder).len(), 3);
        assert_eq!(tree.len(), 3);
        for session in tree {
            let pending = sessions::pending(holder.connection(), session.id).unwrap();
            assert_eq!(pending.len(), 1, "{}", session.name);
        }
    }
    // What the copy sees consumed waits there no more.
    holder.take_halts();
    while copy.follow(&holder, root) {}
    assert_eq!(waiting(&copy), []);
    assert_eq!(copy.sessions(), holder.sessions());
}

/// A node that has an input from another does not give it back to that one, and gives it to every
/// other; given again, as after a restart, it is the same input.
#[test]
fn an_input_that_waits_goes_to_every_node_but_the_one_it_came_from() {
    let (mut holder, mut copy) = (Node::new(), Node::new());
    let (root, listed) = create(holder.id);
    for command in members(&holder, &copy).into_iter().chain([listed]) {
        holder.decide(&command);
        copy.decide(&command);
    }
    let main = sessions::recorded(holder.connection(), root).unwrap();
    let input = halt_of(&main);
    let on = AcceptedOn { root, last: None };
    let given = std::slice::from_ref(&input);
    for accepted in [Accepted::New, Accepted::Duplicate] {
        let taken = accept::handed_over(&mut copy.database, holder.id, on, given).unwrap();
        assert_eq!(taken, Some(vec![accepted]));
    }
    let gives = |to| accept::waiting_inputs(copy.connection(), root, None, Some(to)).unwrap();
    assert_eq!(gives(holder.id), []);
    assert_eq!(gives(NodeId::new()), [(1, input)]);
}

/// A halt that waits at a node as the tree gets there stops the whole subtree from there on: until
/// then that node gave it to no Session under the top.
#[test]
fn a_halt_that_waits_where_the_tree_goes_is_passed_down_there() {
    let (mut holder, mut copy) = (Node::new(), Node::new());
    let (root, listed) = create(holder.id);
    for command in members(&holder, &copy).into_iter().chain([listed]) {
        holder.decide(&command);
        copy.decide(&command);
    }
    holder.root = root;
    let main = sessions::recorded(holder.connection(), root).unwrap();
    for child in ["left", "right"] {
        holder.append(root, created(&main, child).unwrap());
        take_next(&mut copy, &holder, root);
    }
    let halt = halt_of(&main);
    accept::accept(&mut copy.database, std::slice::from_ref(&halt), None).unwrap();
    let halted = |node: &Node| subtree::halted(node.connection(), root, halt.id).unwrap();
    assert_eq!(halted(&copy), [main.reference()]);
    let changed = change_holder(root, 1, copy.id);
    for node in [&mut holder, &mut copy] {
        node.decide(&changed);
    }
    assert_eq!(halted(&copy).len(), 3);
    assert_eq!(halted(&holder), []);
}
