//! What follows the repair of a situation of what a node runs, by what the repair asks.
use crate::status::{CallStep, FixTarget, OwnerAction, Step, next::registry_repair};
use enco_core::{ContentHash, Failure, code};
use enco_kernel::{Cause, ConfigEntry, ContentKind, RegistryError, Unobtained};

fn next(reason: &RegistryError) -> Vec<Step> {
    registry_repair(reason).then_tried()
}

fn unserved_use() -> Cause {
    Cause::Use {
        user: "profile default.reply".into(),
        target: ConfigEntry::Endpoint {
            endpoint: "extra".into(),
        },
        failure: Failure {
            code: code::PROVIDER_NETWORK.into(),
            message: "the service cannot be reached from here".into(),
            retryable: false,
        },
    }
}

fn unopened_secret() -> Cause {
    Cause::Secret {
        plugin: "fixture".parse().unwrap(),
        secret: "TOKEN".parse().unwrap(),
    }
}

fn fix_endpoint() -> Step {
    Step::Fix(FixTarget::Endpoint {
        name: "extra".into(),
    })
}

fn set_secret() -> Step {
    Step::AskOwner(OwnerAction::Secret {
        name: "TOKEN".parse().unwrap(),
    })
}

#[test]
fn a_change_in_the_home_is_registered_whatever_else_was_repaired() {
    let fixed = RegistryError::Rejected(vec![unserved_use()]);
    assert_eq!(next(&fixed), [fix_endpoint(), CallStep::Register.into()]);
    let both = RegistryError::Rejected(vec![unopened_secret(), unserved_use()]);
    assert_eq!(
        next(&both),
        [set_secret(), fix_endpoint(), CallStep::Register.into()]
    );
}

#[test]
fn a_secret_the_owner_sets_is_followed_by_nothing() {
    let reason = RegistryError::Rejected(vec![unopened_secret()]);
    assert_eq!(next(&reason), [set_secret()]);
}

#[test]
fn a_repair_outside_the_home_is_followed_by_asking_the_node_to_try() {
    let reason = RegistryError::Unobtained(Unobtained {
        kind: ContentKind::Artifact,
        hash: ContentHash::of(b"code"),
        unreached: vec!["second".parse().unwrap()],
    });
    let reconnect = Step::AskOwner(OwnerAction::Reconnect {
        node: "second".parse().unwrap(),
    });
    assert_eq!(next(&reason), [reconnect, CallStep::CatchUp.into()]);
}

#[test]
fn a_repair_no_try_can_follow_ends_with_its_own_steps() {
    let reason = RegistryError::FactoryNotShipped("fixture".parse().unwrap());
    let ship = Step::AskOwner(OwnerAction::ShipFactoryCode {
        name: "fixture".parse().unwrap(),
    });
    assert_eq!(next(&reason), [ship]);
}
