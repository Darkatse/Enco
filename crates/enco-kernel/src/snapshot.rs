use crate::{
    ContextSource, Environment, KernelError, Tool, Tools, View,
    arguments::{CallArguments, checked, with_node},
    builtin::KernelTool,
    phrase::unknown_node,
};
use enco_core::*;
use std::{collections::HashSet, sync::Arc};

#[derive(Clone)]
pub(crate) struct Snapshot {
    /// This node, by name.
    pub here: NodeName,
    pub memories: Arc<dyn ContextSource>,
    pub tools: Vec<SnapshotTool>,
    /// The names of the tools a repair needs.
    pub lifeline: Vec<String>,
    pub unavailable: Vec<(String, Failure)>,
    /// The variables registered for the processes this Round's tools start.
    pub environment: Arc<Environment>,
    /// The Space's other nodes, which the calls of this Round may name; empty when the Session is
    /// told of none.
    pub other_nodes: Vec<NodeRef>,
}

#[derive(Clone)]
pub(crate) struct SnapshotTool {
    /// The tool by itself.
    pub spec: ToolSpec,
    /// The tool when a call may name the node to run on; none for one whose calls are the same
    /// wherever they run.
    pub spec_with_node: Option<ToolSpec>,
    /// What answers a call to it.
    pub handler: Handler,
}

/// What answers a call to a Round's tool, given where the tool is defined.
#[derive(Clone)]
pub(crate) enum Handler {
    /// The kernel itself.
    Kernel(KernelTool),
    /// A tool the host implements.
    Host(Arc<dyn Tool>),
    /// A plugin's tool, with the name and code the plugin ran under when the Round bound it.
    Plugin {
        name: PluginName,
        code: CodeRef,
        tools: Arc<dyn Tools>,
    },
}

impl SnapshotTool {
    /// The code a call to it runs here, recorded when the call starts.
    pub fn code(&self) -> ToolCode {
        match &self.handler {
            Handler::Kernel(_) => ToolCode::Native(crate::builtin::code()),
            Handler::Host(tool) => ToolCode::Native(tool.code()),
            Handler::Plugin { code, .. } => ToolCode::Plugin(*code),
        }
    }

    /// Whether what its calls do depends on the node they run on, so that one may name another.
    pub fn uses_machine(&self) -> bool {
        self.spec_with_node.is_some()
    }

    /// What `call`, which a Log holds, gives this tool; it may name a node whether or not calls
    /// can now.
    pub fn recorded_arguments(&self, call: &ToolCall) -> Result<CallArguments, Failure> {
        self.parse(self.spec_with_node.as_ref().unwrap_or(&self.spec), call)
    }

    /// What `call` gives, once it fits `spec`, this tool with or without the node to run on.
    fn parse(&self, spec: &ToolSpec, call: &ToolCall) -> Result<CallArguments, Failure> {
        let given = checked(spec, call)?;
        if self.uses_machine() {
            return parse_arguments(given);
        }
        Ok(CallArguments {
            node: None,
            for_tool: given,
        })
    }
}

impl Snapshot {
    /// The host's tools, then the kernel's own; each name is one tool, and the registry declared
    /// exactly these.
    pub fn new(here: NodeName, deps: &crate::KernelDeps) -> Result<Self, KernelError> {
        let declaration =
            |error: SchemaError| KernelError::Config(format!("tool declaration: {error}"));
        let mut tools = Vec::new();
        for tool in &deps.tools {
            let spec = tool.spec();
            tools.push(SnapshotTool {
                spec_with_node: tool
                    .uses_machine()
                    .then(|| with_node(&spec))
                    .transpose()
                    .map_err(declaration)?,
                spec,
                handler: Handler::Host(tool.clone()),
            });
        }
        for tool in KernelTool::ALL {
            tools.push(SnapshotTool {
                spec: tool.spec().map_err(declaration)?,
                spec_with_node: None,
                handler: Handler::Kernel(tool),
            });
        }
        let mut names = HashSet::new();
        if let Some(twice) = tools.iter().find(|tool| !names.insert(&tool.spec.name)) {
            return Err(KernelError::Config(format!(
                "duplicate tool {}",
                twice.spec.name
            )));
        }
        let declared: std::collections::BTreeSet<_> =
            deps.registry.host_tool_names().iter().collect();
        let actual: std::collections::BTreeSet<_> =
            tools.iter().map(|tool| &tool.spec.name).collect();
        if declared != actual {
            return Err(KernelError::Config(format!(
                "host tool declarations differ from handlers: missing handlers {:?}; undeclared handlers {:?}",
                declared.difference(&actual).collect::<Vec<_>>(),
                actual.difference(&declared).collect::<Vec<_>>()
            )));
        }
        let lifeline = deps.registry.lifeline().to_vec();
        if let Some(missing) = lifeline.iter().find(|name| !actual.contains(name)) {
            return Err(KernelError::Config(format!(
                "lifeline tool {missing} does not exist"
            )));
        }
        Ok(Self {
            here,
            memories: deps.memories.clone(),
            tools,
            lifeline,
            unavailable: Vec::new(),
            environment: Arc::default(),
            other_nodes: Vec::new(),
        })
    }

    /// Freeze the published plugin tools and the registered environment alongside the host's
    /// capabilities for this Round.
    ///
    /// Safe mode leaves the plugin tools out and keeps the environment: it is configuration,
    /// which safe mode does not set aside.
    pub fn for_round(&self, view: &View, safe_mode: bool) -> Self {
        let mut snapshot = self.clone();
        snapshot.unavailable = view.exports.unavailable();
        snapshot.environment = view.environment.clone();
        if safe_mode {
            return snapshot;
        }
        for (name, spec, export) in view.exports.tools() {
            snapshot.tools.push(SnapshotTool {
                spec,
                // A plugin reaches nothing of the machine it runs on.
                spec_with_node: None,
                handler: Handler::Plugin {
                    name: name.clone(),
                    code: export.code,
                    tools: export.adapter,
                },
            });
        }
        snapshot
    }

    /// The tool called `name`, if there is one.
    pub fn tool(&self, name: &str) -> Option<&SnapshotTool> {
        self.tools.iter().find(|tool| tool.spec.name == name)
    }

    /// `tool` as this Round offers it.
    pub fn offered<'a>(&self, tool: &'a SnapshotTool) -> &'a ToolSpec {
        match &tool.spec_with_node {
            Some(spec) if !self.other_nodes.is_empty() => spec,
            _ => &tool.spec,
        }
    }

    /// What `call`, proposed in this Round, gives `tool`.
    pub fn arguments(
        &self,
        tool: &SnapshotTool,
        call: &ToolCall,
    ) -> Result<CallArguments, Failure> {
        tool.parse(self.offered(tool), call)
    }

    /// The other node that a call names as `name`; none when that is this one.
    pub fn other_node(&self, name: &str) -> Result<Option<&NodeRef>, Failure> {
        if name == self.here.as_str() {
            return Ok(None);
        }
        let mut others = self.other_nodes.iter();
        let other = others.find(|other| other.name.as_str() == name);
        other.map(Some).ok_or_else(|| Failure {
            code: code::TOOL_FAILED.into(),
            message: unknown_node(name, &self.other_nodes),
            retryable: false,
        })
    }
}
