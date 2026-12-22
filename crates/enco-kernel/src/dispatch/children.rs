//! `session_halt` and `session_archive`, which wait until a child and its children have stopped.
use super::*;
use crate::{
    builtin::{ChildArguments, ChildCall},
    subtree,
};
use serde_json::{Map, Value};

/// Stop the child of `parent` that the arguments name, as `call` says, and answer with what became
/// of it.
pub(super) async fn answer(
    deps: &Arc<SessionDeps>,
    call: ChildCall,
    parent: SessionRef,
    args: Map<String, Value>,
) -> Result<Outcome, Failure> {
    let ChildArguments { session: short } = parse_arguments(args)?;
    let halted = stop(deps, call, parent, &short)
        .await
        .map_err(|error| failure(&short, error))?;
    let mut text = match call {
        ChildCall::Halt => {
            format!("Halted `{short}` and its children; send `{short}` a message to continue.")
        }
        ChildCall::Archive => format!(
            "Archived `{short}` and its children; the name `{short}` is free for a new child Session."
        ),
    };
    for session in &halted.halt_pending {
        text.push_str(&format!(
            " `{}` is no longer running and records the halt when Enco next starts.",
            session.name
        ));
    }
    Ok(Outcome::Ok {
        value: text.into(),
        images: vec![],
        outgoing: None,
    })
}

async fn stop(
    deps: &Arc<SessionDeps>,
    call: ChildCall,
    parent: SessionRef,
    short: &str,
) -> Result<Halted, KernelError> {
    let name = parent.name.child(short).map_err(SessionLookupError::from)?;
    let child = deps
        .store
        .session_by_name(&name)
        .await?
        .ok_or_else(|| SessionLookupError::Unknown(name.into()))?;
    match call {
        ChildCall::Halt => subtree::halt(deps, child.id, EventSource::Parent, Some(parent)).await,
        ChildCall::Archive => subtree::archive(deps, child.id, Some(parent)).await,
    }
}

fn failure(short: &str, error: KernelError) -> Failure {
    let (code, message) = match error {
        KernelError::Lookup(SessionLookupError::InvalidName(error)) => {
            (code::TOOL_INVALID_ARGUMENTS, error.to_string())
        }
        // The owner may have archived it since it was found.
        KernelError::Lookup(SessionLookupError::Unknown(_) | SessionLookupError::Archived(_)) => (
            code::TOOL_FAILED,
            format!("you have no child Session named `{short}`"),
        ),
        error => (code::TOOL_FAILED, error.to_string()),
    };
    Failure {
        code: code.into(),
        message,
        retryable: false,
    }
}
