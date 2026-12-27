//! The development tools as tools the model calls, running the same operations as the CLI.
use super::failure;
use crate::development::{Development, DevelopmentCall, DevelopmentTool, Failed};
use async_trait::async_trait;
use enco_core::*;
use enco_kernel::{CallContext, Registry, Tool};
use serde_json::{Map, Value, json};
use std::sync::Arc;

/// The development tools' declarations, available before their handlers exist.
///
/// The registry needs the names before it binds the handlers.
pub fn development_tool_specs() -> Result<Vec<ToolSpec>, SchemaError> {
    DevelopmentTool::ALL
        .into_iter()
        .map(DevelopmentTool::spec)
        .collect()
}

/// The development tools, running the same operations as the CLI.
pub fn development_tools(
    development: Arc<Development>,
    registry: Arc<Registry>,
) -> Result<Vec<Arc<dyn Tool>>, SchemaError> {
    DevelopmentTool::ALL
        .into_iter()
        .map(|tool| {
            Ok(Arc::new(DevelopmentHandler {
                development: development.clone(),
                registry: registry.clone(),
                spec: tool.spec()?,
                tool,
            }) as Arc<dyn Tool>)
        })
        .collect()
}

struct DevelopmentHandler {
    development: Arc<Development>,
    registry: Arc<Registry>,
    tool: DevelopmentTool,
    spec: ToolSpec,
}

#[async_trait]
impl Tool for DevelopmentHandler {
    fn code(&self) -> NativeCode {
        super::code()
    }
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn uses_machine(&self) -> bool {
        true
    }

    async fn call(&self, ctx: CallContext, arguments: Map<String, Value>) -> Outcome {
        let call = match self.tool.parse(arguments) {
            Ok(call) => call,
            Err(failure) => return Outcome::Failed { failure },
        };
        let node = ctx.node.clone();
        outcome(self.execute(ctx, call).await, node.as_ref())
    }
    async fn interrupted_call(
        &self,
        call: CallId,
        arguments: Map<String, Value>,
    ) -> Option<Outcome> {
        let development = &self.development;
        let registry = &self.registry;
        let parsed = match self.tool.parse(arguments) {
            Ok(parsed) => parsed,
            Err(failure) => return Some(Outcome::Failed { failure }),
        };
        let registered = match parsed {
            DevelopmentCall::Apply(_) => development.interrupted_apply(registry, call).await,
            DevelopmentCall::Rename(args) => development
                .interrupted_rename(registry, call, &args.name, &args.to)
                .await
                .map(|registration| vec![registration.into()]),
            // They register nothing, and no record tells of them.
            DevelopmentCall::History(_)
            | DevelopmentCall::Rewind(_)
            | DevelopmentCall::Scaffold(_) => return None,
        };
        let document = registered.map(|made| crate::status::interrupted_document(&made).into());
        Some(outcome(document, None))
    }
}

/// An operation's result or failure as the outcome of the call that asked for it; `node` names this
/// node when the Session is on another.
fn outcome(result: Result<Value, Box<Failed>>, node: Option<&NodeName>) -> Outcome {
    match result {
        Ok(value) => Outcome::Ok {
            value,
            images: vec![],
            outgoing: None,
        },
        Err(failed) => {
            let failure = failure::failure(failed.code(), failed.document(node));
            if failed.decision_unknown() {
                Outcome::Unknown { failure }
            } else {
                Outcome::Failed { failure }
            }
        }
    }
}

impl DevelopmentHandler {
    async fn execute(&self, ctx: CallContext, call: DevelopmentCall) -> Result<Value, Box<Failed>> {
        let agent = |reason| Initiator::Agent {
            session: ctx.session,
            call: ctx.call,
            reason,
        };
        let development = &self.development;
        let registry = &self.registry;
        let node = ctx.node.as_ref();
        Ok(match call {
            DevelopmentCall::Apply(args) => development
                .apply(registry, agent(args.reason), &ctx.cancel)
                .await?
                .document(node)
                .into(),
            DevelopmentCall::History(query) => development
                .history(registry, query, &ctx.cancel)
                .await?
                .document(node)
                .into(),
            DevelopmentCall::Rewind(args) => development
                .rewind(registry, args, &ctx.cancel)
                .await?
                .document(node)
                .into(),
            DevelopmentCall::Scaffold(args) => {
                json!({"files": development.scaffold(registry, &args.name).await?})
            }
            DevelopmentCall::Rename(args) => crate::status::registration_document(
                &development
                    .rename(
                        registry,
                        &args.name,
                        &args.to,
                        agent(args.reason),
                        &ctx.cancel,
                    )
                    .await?,
                node,
            )
            .into(),
        })
    }
}
