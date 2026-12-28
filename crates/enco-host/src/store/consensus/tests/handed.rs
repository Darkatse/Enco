//! A follower's commands are decided by the leader over the link, through cuts and crashes.
use super::{
    scene::{Outcome, Scene},
    script::{Script, member},
    submit::DECISION_DEADLINE,
    *,
};
use enco_core::{Creation, IfTaken, ProfileName, WorkingDir};

/// A command creating a root, its identity fixed for `drawn`.
pub(super) fn root_command(drawn: u32) -> Command {
    Command {
        id: format!("{drawn:026}").parse().unwrap(),
        body: CommandBody::CreateRoot {
            root: Root::try_from(Creation {
                id: SessionId::new(),
                name: "work".parse().unwrap(),
                parent: None,
                created_at: DateTime::from_timestamp(1_700_000_000 + i64::from(drawn), 1).unwrap(),
                binding: Binding::first(NodeId::new()),
                profile: ProfileName::default(),
                working_dir: WorkingDir::new(NodeId::new(), "/work".into()).unwrap(),
            })
            .unwrap(),
            if_taken: IfTaken::Reuse,
        },
    }
}

/// A few resend pauses, in which a handed command that was still being sent would arrive.
const RESEND_SPAN: Duration = Duration::from_secs(5);

/// The founder `a` and the follower `b` submit commands with fixed identities as the driver
/// hands them out, scene by scene.
#[test]
fn a_followers_commands_are_decided_by_the_leader_over_the_link() {
    let mut scene = Scene::of(&[
        ("a", CreatedTo::Found),
        ("b", CreatedTo::Join(JoinAs::FullNode)),
    ]);
    let mut script = Script::new(1, scene.node("a"));

    // The founder founds the Space and the follower joins it.
    let joining = Command {
        id: script.id(),
        body: CommandBody::Join {
            member: member(scene.node("b"), "second"),
            secrets: BTreeMap::new(),
        },
    };
    scene.give("a", Command::found(member(scene.node("a"), "first")));
    scene.give("a", joining.clone());
    scene.until("saw the follower join", |told| told.holds("b", joining.id));

    // Connected: the follower's submit is decided.
    assert_eq!(scene.submit("b", root_command(10)).0, Outcome::Decided);

    // Cut before the submit, mended five seconds later: decided well within the deadline.
    scene.sim.partition("a", "b");
    let started = scene.sim.elapsed();
    let second = root_command(11);
    scene.give("b", second.clone());
    scene.wait(Duration::from_secs(5));
    scene.sim.repair("a", "b");
    assert_eq!(scene.result(second.id), Outcome::Decided);
    assert!(scene.sim.elapsed() - started < DECISION_DEADLINE);

    // Cut for good: the decision is unknown, no earlier than the deadline.
    scene.sim.partition("a", "b");
    let third = root_command(12);
    let (outcome, took) = scene.submit("b", third.clone());
    assert_eq!(outcome, Outcome::Unknown);
    assert!(took >= DECISION_DEADLINE);
    // Once the deadline has passed nothing more is sent: mended again, the leader still
    // holds no decision of the command.
    scene.sim.repair("a", "b");
    scene.wait(RESEND_SPAN);
    assert!(!scene.holds("a", third.id));
    // The founder decides the same command under the same identity, and the follower comes
    // to hold its decision.
    scene.give("a", third.clone());
    scene.until("held the third command's decision", |told| {
        told.holds("b", third.id)
    });

    // The leader down when the follower hands a command, back five seconds later: decided.
    scene.sim.crash("a");
    let fourth = root_command(13);
    scene.give("b", fourth.clone());
    scene.wait(Duration::from_secs(5));
    scene.sim.bounce("a");
    assert_eq!(scene.result(fourth.id), Outcome::Decided);

    // Restarted, the follower submits a command its database has decided: decided without
    // another write, so the leader's applied index is what it was.
    scene.told.lock().unwrap().applied.remove("b");
    scene.sim.bounce("b");
    scene.until("saw the follower back", |told| {
        told.applied.get("b").copied().flatten().is_some()
    });
    let applied = |scene: &Scene| scene.told.lock().unwrap().applied["a"];
    let applied_before = applied(&scene);
    assert_eq!(scene.submit("b", third).0, Outcome::Decided);
    scene.wait(RESEND_SPAN);
    assert_eq!(applied(&scene), applied_before);

    let held = scene.end();
    assert_eq!(held[0], held[1]);
}
