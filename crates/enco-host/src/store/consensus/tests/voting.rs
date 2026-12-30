//! Three members vote, one of them a witness: any one of them may go, and who voted before may be
//! taken off the list.
use super::{
    handed::root_command,
    scene::{Outcome, Scene},
    script::{Script, member},
    *,
};
use enco_core::MemberKind;
use rand::{RngExt, SeedableRng, rngs::StdRng};

/// How long electing another leader takes at most, and having it decide a command.
const ELECTION: Duration = Duration::from_secs(14);
/// How long a node that was away takes at most to catch up, once it is back.
const CATCHING_UP: Duration = Duration::from_secs(10);

/// A Space founded by the first of `hosts` that the others joined; those named in `witnesses` as
/// witnesses. Exactly `voters` vote.
pub(super) fn space(
    hosts: &[&'static str],
    witnesses: &[&'static str],
    voters: &[&'static str],
) -> Scene {
    let created = |host: &&'static str| {
        let created_to = match (*host == hosts[0], witnesses.contains(host)) {
            (true, _) => CreatedTo::Found,
            (false, true) => CreatedTo::Join(JoinAs::Witness),
            (false, false) => CreatedTo::Join(JoinAs::FullNode),
        };
        (*host, created_to)
    };
    let mut scene = Scene::of(&hosts.iter().map(created).collect::<Vec<_>>());
    let mut script = Script::new(1, scene.node(hosts[0]));
    let founder = hosts[0];
    found(&mut scene, founder);
    for host in &hosts[1..] {
        let kind = witnesses.contains(host).then_some(MemberKind::Witness);
        join(&mut scene, founder, script.id(), host, kind);
    }
    vote(&mut scene, founder, script.id(), voters);
    scene.until_voting(voters, hosts);
    scene
}

/// Have `founder` found the Space.
fn found(scene: &mut Scene, founder: &'static str) {
    let founding = Command::found(member(scene.node(founder), founder));
    assert_eq!(scene.submit(founder, founding).0, Outcome::Decided);
}

/// Have `founder` let `host` join, under the identity `id`; as a full node unless `kind` is given.
fn join(
    scene: &mut Scene,
    founder: &'static str,
    id: CommandId,
    host: &str,
    kind: Option<MemberKind>,
) {
    let mut joining = member(scene.node(host), host);
    joining.kind = kind.unwrap_or(joining.kind);
    let body = CommandBody::Join {
        member: joining,
        secrets: BTreeMap::new(),
    };
    assert_eq!(
        scene.submit(founder, Command { id, body }).0,
        Outcome::Decided
    );
}

/// Have `host` name `voters` as those that vote, under the identity `id`.
fn vote(scene: &mut Scene, host: &'static str, id: CommandId, voters: &[&str]) {
    let voters = voters.iter().map(|host| scene.node(host)).collect();
    let body = CommandBody::SetVoters { voters };
    assert_eq!(scene.submit(host, Command { id, body }).0, Outcome::Decided);
}

/// The host that leads, once there is one among `hosts` that decides what it is given.
pub(super) fn leader(scene: &mut Scene, hosts: &[&'static str]) -> &'static str {
    let leads = |told: &scene::Told| {
        hosts
            .iter()
            .copied()
            .find(|host| told.leading.contains(host))
    };
    scene.until("had a leader", |told| leads(told).is_some());
    leads(&scene.told.lock().unwrap()).unwrap()
}

#[test]
fn an_entry_that_only_the_witness_has_survives_and_a_full_node_leads_again() {
    let mut scene = space(&["a", "b", "w"], &["w"], &["a", "b", "w"]);
    // The founder and the witness decide a command by themselves, and the founder is gone before
    // the other full node hears of it.
    scene.sim.partition("a", "b");
    let last = root_command(100);
    assert_eq!(scene.submit("a", last.clone()).0, Outcome::Decided);
    assert!(!scene.holds("b", last.id));
    scene.crash("a");
    scene.told.lock().unwrap().led.clear();

    let (outcome, took) = scene.submit("b", root_command(101));
    assert_eq!(outcome, Outcome::Decided);
    assert!(took < 2 * ELECTION, "{took:?}");
    assert!(scene.holds("b", last.id));
    assert_eq!(scene.told.lock().unwrap().led, ["w", "b"]);
}

#[test]
fn a_witness_does_not_lead_while_a_full_node_can() {
    let mut scene = space(&["a", "b", "w"], &["w"], &["a", "b", "w"]);
    for round in 0..20 {
        let gone = leader(&mut scene, &["a", "b"]);
        let left = if gone == "a" { "b" } else { "a" };
        scene.crash(gone);
        let (outcome, took) = scene.submit(left, root_command(100 + round));
        assert_eq!(outcome, Outcome::Decided);
        assert!(took < ELECTION, "round {round}: {took:?}");
        scene.sim.bounce(gone);
        let id = root_command(100 + round).id;
        scene.until("caught up", |told| told.holds(gone, id));
        scene.until_connected();
    }
    assert!(!scene.told.lock().unwrap().led.contains(&"w"));
    let held = scene.end();
    assert_eq!(held[0], held[1]);
}

#[test]
fn a_command_goes_to_the_new_leader_without_waiting_for_the_answer_of_the_old_one() {
    let mut scene = space(&["a", "b", "w"], &["w"], &["a", "b", "w"]);
    assert_eq!(leader(&mut scene, &["a", "b"]), "a");
    // The connection with the one that leads is dead, and nobody has noticed yet.
    scene.cut_off("a");
    let (outcome, took) = scene.submit("b", root_command(100));
    assert_eq!(outcome, Outcome::Decided);
    assert!(took < LOST_AFTER, "{took:?}");

    // Two of three are gone: nothing was sent, and nothing will be decided.
    scene.cut_off("w");
    scene.wait(LOST_AFTER + ELECTION);
    let (outcome, took) = scene.submit("b", root_command(101));
    assert_eq!(outcome, Outcome::Nothing);
    assert!(took < Duration::from_secs(2), "{took:?}");
}

#[test]
fn whoever_leads_next_completes_a_change_of_the_voters_and_one_taken_off_the_list_leads_no_more() {
    let mut scene = space(&["a", "b", "c", "w"], &["w"], &["a"]);
    // The founder alone decides that others vote, and is off the list itself: it steps down.
    vote(&mut scene, "a", root_command(100).id, &["b", "c", "w"]);
    scene.until_voting(&["b", "c", "w"], &["a", "b", "c", "w"]);
    let first = leader(&mut scene, &["b", "c"]);
    scene.crash("a");
    let (outcome, took) = scene.submit(first, root_command(101));
    assert_eq!(outcome, Outcome::Decided);
    assert!(took < Duration::from_secs(2), "{took:?}");
    scene.sim.bounce("a");

    // The one that leads decides another change, and is gone before the group follows it.
    let other = if first == "b" { "c" } else { "b" };
    vote(&mut scene, first, root_command(102).id, &["a", other, "w"]);
    scene.crash(first);
    let id = root_command(102).id;
    scene.until("had the change decided", |told| told.holds(other, id));
    scene.until_voting(&["a", other, "w"], &["a", other, "w"]);
    // The witness may have led for a moment, when only it had the change; a full node leads now.
    leader(&mut scene, &["a", other]);
}

#[test]
fn a_node_that_was_away_hears_the_log_from_a_leader_that_joined_meanwhile() {
    let mut scene = Scene::of(&[
        ("a", CreatedTo::Found),
        ("laptop", CreatedTo::Join(JoinAs::FullNode)),
        ("b", CreatedTo::Join(JoinAs::FullNode)),
        ("w", CreatedTo::Join(JoinAs::Witness)),
    ]);
    found(&mut scene, "a");
    let joined = root_command(1).id;
    join(&mut scene, "a", joined, "laptop", None);
    scene.until("joined", |told| told.holds("laptop", joined));
    scene.crash("laptop");

    // Two more join and vote while it is away, and one of them leads once the founder has gone.
    join(&mut scene, "a", root_command(2).id, "b", None);
    let witness = Some(MemberKind::Witness);
    join(&mut scene, "a", root_command(3).id, "w", witness);
    vote(&mut scene, "a", root_command(4).id, &["a", "b", "w"]);
    scene.until_voting(&["a", "b", "w"], &["a", "b", "w"]);
    scene.crash("a");
    assert_eq!(leader(&mut scene, &["b"]), "b");
    let last = root_command(5);
    assert_eq!(scene.submit("b", last.clone()).0, Outcome::Decided);
    scene.sim.bounce("a");
    scene.until("caught up", |told| told.holds("a", last.id));

    // It knows the founder alone, which leads no more.
    comes_back(&mut scene, "laptop", last.id);
    assert!(scene.told.lock().unwrap().leading.contains("b"));
    let own = root_command(6);
    assert_eq!(scene.submit("laptop", own).0, Outcome::Decided);
    scene.until_connected();
}

#[test]
fn a_node_that_was_away_learns_of_the_leader_from_a_member_that_is_behind_as_well() {
    let away = CreatedTo::Join(JoinAs::FullNode);
    let mut scene = Scene::of(&[
        ("a", CreatedTo::Found),
        ("laptop", away),
        ("tablet", away),
        ("b", CreatedTo::Join(JoinAs::FullNode)),
    ]);
    found(&mut scene, "a");
    join(&mut scene, "a", root_command(1).id, "laptop", None);
    let joined = root_command(2).id;
    join(&mut scene, "a", joined, "tablet", None);
    scene.until("joined", |told| {
        ["laptop", "tablet"]
            .iter()
            .all(|host| told.holds(host, joined))
    });
    scene.crash("laptop");
    scene.crash("tablet");

    // Another joins and alone votes while the two are away.
    join(&mut scene, "a", root_command(3).id, "b", None);
    vote(&mut scene, "a", root_command(4).id, &["b"]);
    scene.until_voting(&["b"], &["a", "b"]);
    assert_eq!(leader(&mut scene, &["b"]), "b");
    let last = root_command(5);
    assert_eq!(scene.submit("b", last.clone()).0, Outcome::Decided);

    // The tablet hears of it from the founder, and has no way to it.
    scene.sim.partition("tablet", "b");
    scene.sim.bounce("tablet");
    scene.wait(CATCHING_UP);
    let unavailable = scene.told.lock().unwrap().unavailable["tablet"].clone();
    assert!(unavailable.is_some_and(|why| why.contains("`b`")));
    let (outcome, took) = scene.submit("tablet", root_command(7));
    assert_eq!(outcome, Outcome::Nothing);
    assert!(took < Duration::from_secs(2), "{took:?}");
    scene.crash("a");

    // The laptop finds the tablet alone.
    comes_back(&mut scene, "laptop", last.id);
    assert!(!scene.holds("tablet", last.id));
    let own = root_command(6);
    assert_eq!(scene.submit("laptop", own).0, Outcome::Decided);
}

#[test]
fn a_leader_that_was_cut_off_learns_that_the_others_went_on_without_it() {
    let hosts = ["a", "b", "w", "laptop", "c"];
    let mut scene = Scene::of(&hosts.map(|host| {
        let created_to = match host {
            "a" => CreatedTo::Found,
            "w" => CreatedTo::Join(JoinAs::Witness),
            _ => CreatedTo::Join(JoinAs::FullNode),
        };
        (host, created_to)
    }));
    found(&mut scene, "a");
    join(&mut scene, "a", root_command(1).id, "b", None);
    let witness = Some(MemberKind::Witness);
    join(&mut scene, "a", root_command(2).id, "w", witness);
    join(&mut scene, "a", root_command(3).id, "laptop", None);
    vote(&mut scene, "a", root_command(4).id, &["a", "b", "w"]);
    scene.until_voting(&["a", "b", "w"], &["a", "b", "w", "laptop"]);
    assert_eq!(leader(&mut scene, &["a"]), "a");

    // The other voters go on, and in the end another node votes in place of all three.
    scene.cut_off("a");
    scene.crash("laptop");
    assert_eq!(leader(&mut scene, &["b"]), "b");
    join(&mut scene, "b", root_command(5).id, "c", None);
    vote(&mut scene, "b", root_command(6).id, &["c"]);
    scene.until_voting(&["c"], &["b", "c"]);
    assert_eq!(leader(&mut scene, &["c"]), "c");
    let last = root_command(7);
    assert_eq!(scene.submit("c", last.clone()).0, Outcome::Decided);

    // The laptop hears of it, and has no way to the one that votes; then those that told it go.
    scene.sim.partition("laptop", "c");
    scene.sim.bounce("laptop");
    scene.wait(CATCHING_UP);
    scene.crash("b");
    scene.crash("w");

    // The one that led is back, finds the laptop, and still takes itself for the leader.
    assert!(scene.told.lock().unwrap().leading.contains("a"));
    let back = scene.sim.elapsed();
    scene.mend("a");
    scene.until("caught up", |told| told.holds("a", last.id));
    let took = scene.sim.elapsed() - back;
    assert!(took < 2 * CATCHING_UP, "{took:?}");
    let own = root_command(8);
    assert_eq!(scene.submit("a", own).0, Outcome::Decided);
}

/// Have `host`, which was away, come back, and hold the decision of the command `last` in time.
fn comes_back(scene: &mut Scene, host: &'static str, last: CommandId) {
    scene.sim.bounce(host);
    let back = scene.sim.elapsed();
    scene.until("caught up", |told| told.holds(host, last));
    let took = scene.sim.elapsed() - back;
    assert!(took < CATCHING_UP, "{took:?}");
}

/// One of the three voters after another is cut off or crashes, for a while each, and commands keep
/// coming from the others.
fn rolling(seed: u64) {
    const ROUNDS: u32 = 12;
    let hosts = ["a", "b", "w"];
    let mut scene = space(&hosts, &["w"], &hosts);
    let mut dice = StdRng::seed_from_u64(seed);
    for round in 0..ROUNDS {
        let gone = hosts[dice.random_range(0..hosts.len())];
        let crashes = dice.random_bool(0.5);
        match crashes {
            true => scene.crash(gone),
            false => scene.cut_off(gone),
        }
        scene.wait(Duration::from_millis(dice.random_range(0..8_000)));
        let left: Vec<_> = hosts.into_iter().filter(|host| *host != gone).collect();
        for (part, host) in left.into_iter().enumerate() {
            let command = root_command(1_000 + 2 * round + u32::try_from(part).unwrap());
            // One that was handed to a node that then went may have been decided all the same:
            // under the same identity it is settled.
            let settled = (0..3).any(|_| scene.submit(host, command.clone()).0 == Outcome::Decided);
            assert!(settled, "round {round}: {host} without {gone}");
        }
        match crashes {
            true => scene.sim.bounce(gone),
            false => scene.mend(gone),
        }
        // The next one goes only once this one is back: two of three are too many.
        scene.until_connected();
    }
    let last = root_command(1_000 + 2 * ROUNDS - 1).id;
    scene.until("caught up", |told| {
        hosts.iter().all(|host| told.holds(host, last))
    });
    let held = scene.end();
    assert!(held.iter().all(|other| *other == held[0]));
    let decided = |id| {
        let of_it = held[0]
            .iter()
            .filter(|row| matches!(row, control::TableWrite::Decision(of, _) if *of == id));
        of_it.count()
    };
    for command in 0..2 * ROUNDS {
        assert_eq!(decided(root_command(1_000 + command).id), 1);
    }
}

#[test]
fn any_one_of_three_voters_may_go_while_commands_keep_coming() {
    std::thread::scope(|scope| {
        for seed in 0..6 {
            scope.spawn(move || rolling(seed));
        }
    });
}
