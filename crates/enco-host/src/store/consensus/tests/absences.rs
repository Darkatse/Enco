//! A member that goes silent is recorded as absent and says itself that it is back, while every
//! member is confirmed again and again by whoever leads.
use super::{
    scene::Outcome,
    script::Script,
    voting::{leader, space},
    *,
};
use enco_kernel::{AbsentKind, ContactHere};

/// How long one that leads takes at most to have a silent member recorded, and the record to reach
/// the others.
const NOTICED: Duration = Duration::from_secs(9);
/// How long the others wait for a node that is often offline, once they know that it is absent.
const WAITED: Duration = Duration::from_secs(30);
/// How long a node that is well goes unconfirmed at most: a round before the one that leads goes,
/// the election of another, and the way there and back.
const UNCONFIRMED: Duration = Duration::from_secs(17);

/// Three that vote and `m`, which does not and is often offline.
fn with_a_laptop() -> scene::Scene {
    let mut scene = space(&["a", "b", "w", "m"], &["w"], &["a", "b", "w"]);
    let mut script = Script::new(2, scene.node("a"));
    let body = CommandBody::UpdateMember {
        node: scene.node("m"),
        addresses: None,
        relay: Default::default(),
        uptime: Some(Uptime::OftenOffline),
    };
    // The identities of the script that set the scene come first.
    script.drawn = 1_000;
    let declared = Command {
        id: script.id(),
        body,
    };
    assert_eq!(scene.submit("m", declared).0, Outcome::Decided);
    scene.until_connected();
    scene
}

#[test]
fn a_silent_member_is_gone_once_its_time_has_run_out_and_back_once_it_says_so() {
    let mut scene = with_a_laptop();
    let m = scene.node("m");
    let gone = move |told: &scene::Told, host| {
        let absent = told.contact[host].absence_of(m);
        absent.filter(|absent| absent.gone).map(|gone| gone.kind)
    };
    let start = scene.sim.elapsed();
    scene.cut_off("m");
    scene.until("recorded the absence", |told| told.absent["b"].contains(&m));
    assert!(scene.sim.elapsed() - start < NOTICED);
    assert_eq!(gone(&scene.told.lock().unwrap(), "b"), None);
    let recorded = scene.sim.elapsed();
    scene.until("found it gone", |told| gone(told, "b").is_some());
    let waited = scene.sim.elapsed() - recorded;
    assert!(waited >= WAITED && waited < WAITED + NOTICED, "{waited:?}");
    assert_eq!(
        gone(&scene.told.lock().unwrap(), "b"),
        Some(AbsentKind::OftenOffline)
    );
    // It is the one that knows no better, and says nothing of the others.
    scene.until("lost contact", |told| {
        matches!(told.contact["m"].here, ContactHere::Lost(_))
    });
    assert!(scene.told.lock().unwrap().contact["m"].absent.is_empty());

    scene.mend("m");
    scene.until("was back", |told| {
        !told.absent["b"].contains(&m) && told.contact["m"].here == ContactHere::Regained
    });
    assert_eq!(gone(&scene.told.lock().unwrap(), "b"), None);
    scene.wait(Duration::from_mins(4));
    assert!(scene.told.lock().unwrap().contact["b"].back.is_empty());
    scene.until("was back for good", |told| {
        told.contact["b"].back.iter().any(|back| back.id == m)
            && told.contact["m"].here == ContactHere::Steady
    });
}

#[test]
fn no_member_that_is_well_is_unconfirmed_for_long_when_the_one_that_leads_goes() {
    let mut scene = with_a_laptop();
    let gone = leader(&mut scene, &["a", "b"]);
    let left = if gone == "a" { "b" } else { "a" };
    let start = scene.sim.elapsed();
    scene.crash(gone);
    scene.wait(2 * UNCONFIRMED);
    let told = scene.told.lock().unwrap();
    for host in [left, "w", "m"] {
        let mut last = start;
        for at in told.confirmed[host].iter().filter(|at| **at > start) {
            assert!(*at - last < UNCONFIRMED, "{host}: {:?}", *at - last);
            last = *at;
        }
        assert!(last > start, "{host} was never confirmed again");
        assert_eq!(told.contact[host].here, ContactHere::Steady);
    }
    let node = scene.node(gone);
    assert!(told.absent[left].contains(&node));
}

/// The one that leads goes on leading without a majority, so a member that is connected with it
/// alone learns only by not being confirmed that nothing is decided.
#[test]
fn a_member_that_only_reaches_a_leader_without_a_majority_does_not_count_on_it() {
    let mut scene = with_a_laptop();
    let alone = leader(&mut scene, &["a", "b"]);
    let left = if alone == "a" { "b" } else { "a" };
    for other in [left, "w"] {
        scene.sim.partition(alone, other);
        scene.sim.partition("m", other);
    }
    scene.wait(LOST_AFTER + UNCONFIRMED);
    let told = scene.told.lock().unwrap();
    assert!(told.connected["m"].contains(&scene.node(alone)));
    let unavailable = told.unavailable["m"].clone().unwrap();
    for other in [left, "w"] {
        assert!(unavailable.contains(&format!("`{other}`")), "{unavailable}");
    }
    assert!(
        !unavailable.contains(&format!("`{alone}`")),
        "{unavailable}"
    );
}
