//! The host's native tools, and the lifeline: the repair tools that every reply offers unless its
//! profile turns this off.
pub(crate) mod development;
pub(crate) mod failure;
mod files;
mod message;
pub use development::{development_tool_specs, development_tools};
mod shell;

use crate::background::BackgroundCommands;
use enco_core::{Failure, Home, NativeCode, NodeId, SchemaError, ToolSpec, WorkingDir};
use enco_kernel::{Secrets, Tool};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// The repair tools that every reply must offer, unless its profile sets
/// `requires_lifeline = false`.
///
/// They are the minimum the Agent needs to repair Enco, in safe mode and in ordinary operation.
pub const LIFELINE: [&str; 9] = [
    "fs_read",
    "fs_write",
    "fs_edit",
    "fs_list",
    "shell_exec",
    "shell_stop",
    crate::development::STATUS,
    crate::development::APPLY,
    crate::development::REWIND,
];

/// The native tools' declarations, available before their handlers exist.
pub fn native_tool_specs() -> Result<Vec<ToolSpec>, SchemaError> {
    let files = files::kinds().into_iter().map(files::Kind::spec);
    let others = [message::spec(), shell::exec_spec(), shell::stop_spec()];
    files.chain(others).collect()
}

/// The native tools of `node`, whose home is `home`: the file tools, `message_send`, `shell_exec`
/// and `shell_stop`.
///
/// A relative path is resolved against each Round's working directory. The tools share the
/// working-directory checks and ordinary Tool dispatch. `shell_exec` gives its command the
/// registered variables, reading the secrets among them from `secrets`. A command that takes longer
/// than its call waits is kept running by `background`, and `shell_stop` stops it there.
pub fn native_tools(
    node: NodeId,
    home: Home,
    secrets: Arc<dyn Secrets>,
    background: Arc<BackgroundCommands>,
) -> Result<Vec<Arc<dyn Tool>>, SchemaError> {
    let paths = LocalPaths { node, home };
    let file = |kind| Ok(Arc::new(files::FileTool::new(paths.clone(), kind)?) as Arc<dyn Tool>);
    let mut tools = files::kinds()
        .into_iter()
        .map(file)
        .collect::<Result<Vec<_>, SchemaError>>()?;
    tools.push(Arc::new(message::MessageSend::new(paths.clone())?));
    let shell_exec = shell::ShellExec::new(paths, secrets, background.clone())?;
    tools.push(Arc::new(shell_exec));
    tools.push(Arc::new(shell::ShellStop::new(background)?));
    Ok(tools)
}

/// The node the tools run on, against which they read the paths the Agent gives them.
#[derive(Clone)]
pub(crate) struct LocalPaths {
    node: NodeId,
    home: Home,
}

impl LocalPaths {
    /// The path that `path`, an argument of a call working in `working_dir`, leads to.
    ///
    /// An absolute path and one that starts with `~` or `$ENCO_HOME` stand alone; a relative one
    /// needs the working directory.
    async fn resolve(&self, working_dir: &WorkingDir, path: &str) -> Result<PathBuf, Failure> {
        let path = self.home.expand(path);
        if path.is_absolute() {
            return Ok(path);
        }
        Ok(self.working_dir(working_dir).await?.join(path))
    }

    /// `working_dir` as a directory on this node; nothing here creates it.
    async fn working_dir<'d>(&self, working_dir: &'d WorkingDir) -> Result<&'d Path, Failure> {
        let unavailable = |reason| failure::working_dir_unavailable(working_dir, reason);
        if working_dir.node != self.node {
            return Err(unavailable("it is on another node".into()));
        }
        let metadata = tokio::fs::metadata(working_dir.path())
            .await
            .map_err(|error| unavailable(error.to_string()))?;
        if !metadata.is_dir() {
            return Err(unavailable("not a directory".into()));
        }
        Ok(working_dir.path())
    }
}

pub(crate) fn code() -> NativeCode {
    NativeCode {
        name: "host-tools".into(),
        version: env!("CARGO_PKG_VERSION").into(),
    }
}
