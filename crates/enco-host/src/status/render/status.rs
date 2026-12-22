//! The document that `self_status` returns.
//!
//! What needs attention comes first, then the layers of every unit, then recent
//! registrations, the control plane, the secrets, the environment, Sessions and channels.
use super::{
    cell, code, environment, health, history, home_state, link, next, path, situations, step,
};
use crate::{
    channel::ChannelState,
    clock::local_time,
    development::{InstructionsUnit, PluginUnit},
    status::{CallStep, Status, Step},
};
use enco_core::{
    ContentHash, Health, InstructionsFile, IntentPath, PluginCode, RegistrationId, Settlement, Tz,
};
use enco_kernel::{Activation, Located, Running, Selection, SessionStatus, Unavailable, described};

impl Status {
    /// The status as the Markdown document `self_status` shows.
    pub fn document(&self) -> String {
        let attention = self.attention();
        let timezone = self.node.execution.timezone;
        let mut out = String::from("# Enco status\n\n");
        match attention.len() {
            0 => out.push_str("Nothing needs attention.\n"),
            1 => out.push_str("1 item needs attention.\n"),
            count => out.push_str(&format!("{count} items need attention.\n")),
        }
        if !attention.is_empty() {
            out.push_str("\n## Needs attention\n\n");
            for (index, situation) in attention.iter().enumerate() {
                out.push_str(&format!(
                    "{}. {}\n   {}\n\n",
                    index + 1,
                    situations::facts(&situation.kind),
                    next(&situation.next)
                ));
            }
        }
        out.push_str("\n## Plugins, configuration and instructions\n\nThe paths under `node/` are this node's own: it registers them by itself, as `<node>:<number>`, and no other node holds them.\n\n| Path | Running | Registered | Home |\n|---|---|---|---|\n");
        let config = &self.development.configuration;
        out.push_str(&format!(
            "| {} | registration {} | registration {} | {} |\n",
            path(&IntentPath::Configuration),
            config.registry.running,
            config.registry.registered,
            home_state(&config.home)
        ));
        for (name, plugin) in &self.development.plugins {
            out.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                path(&IntentPath::Plugin(name.clone())),
                cell(&running(plugin)),
                cell(&registered(plugin)),
                cell(&home(plugin, self.development.plugins_unreadable.is_some()))
            ));
        }
        for (file, unit) in &self.development.instructions {
            let layer = |registration: Option<RegistrationId>, none: &str| match registration {
                Some(registration) => format!("registration {registration}"),
                None => none.into(),
            };
            out.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                path(&IntentPath::Instructions(file.clone())),
                layer(unit.running, "not in effect"),
                layer(unit.registered, "not registered"),
                cell(&instructions_home(
                    file,
                    unit,
                    self.development.profiles_unreadable.is_some(),
                ))
            ));
        }
        // A unit of the node's own has two layers: what is registered is what is read.
        for (unit, layers) in &self.development.node {
            let (read, registered) = match &layers.registered {
                Some(registration) => {
                    ("read as registered", format!("registration {registration}"))
                }
                None => ("not read", "not registered".into()),
            };
            out.push_str(&format!(
                "| {} | {read} | {registered} | {} |\n",
                path(&IntentPath::Node(*unit)),
                home_state(&layers.home)
            ));
        }
        out.push_str(&format!(
            "\n## Recent registrations\n\nTimes are in {timezone}.\n\n"
        ));
        let recent = &self.development.recent_registrations;
        out.push_str(&history::entries(recent, timezone));
        // Both hints follow the list above: older than its last entry, and its first in full.
        let older = recent
            .last()
            .filter(|_| self.development.earlier_registrations)
            .map(|oldest| CallStep::List(Some(oldest.id.clone())));
        let latest = recent
            .first()
            .map(|latest| CallStep::Show(latest.id.clone()));
        let more: Vec<_> = older
            .into_iter()
            .chain(latest)
            .map(|call| step(&Step::Call(call)))
            .collect();
        if !more.is_empty() {
            out.push_str(&format!("\nMore: {}.\n", more.join("; ")));
        }
        control_plane(&mut out, self);
        out.push_str("\n## Secrets\n\n");
        out.push_str(&self.node.secrets.document());
        out.push_str("\n## Environment\n\n");
        out.push_str(&environment::document(&self.node.environment));
        node(&mut out, self, timezone);
        out
    }
}

fn running(plugin: &PluginUnit) -> String {
    let Some(status) = &plugin.running else {
        return "not running".into();
    };
    let factory = plugin.factory();
    match &status.running {
        Running::Stopped => "stopped".into(),
        Running::Unavailable { activation, .. } => {
            format!("{} · cannot be served", selected(activation, factory))
        }
        Running::Serving { activation, .. } => selected(activation, factory),
    }
}

fn registered(plugin: &PluginUnit) -> String {
    let Some(registered) = &plugin.registered else {
        return "not registered".into();
    };
    let mut text = match &registered.plugin.selected {
        Some(selection) => registered_code(selection, plugin.factory()),
        None => "not registered".into(),
    };
    if registered.another_sdk {
        text.push_str(" · another SDK");
    }
    text
}

/// Registered code as a cell, as it stands on this node; `factory` is this host's factory code
/// for the plugin.
fn registered_code(selection: &Selection, factory: Option<ContentHash>) -> String {
    match selection.here {
        Some(here) => code_cell(here.code(), factory, selection.health.as_ref()),
        None => format!(
            "registration {} · follows the host, which ships no factory code for it",
            selection.registration
        ),
    }
}

/// Selected code as a cell: the registration that last changed it, or factory code and whose it
/// is, and its standing on this node.
fn selected(activation: &Activation, factory: Option<ContentHash>) -> String {
    code_cell(
        activation.reference.code(),
        factory,
        activation.health.as_ref(),
    )
}

fn code_cell(code: PluginCode, factory: Option<ContentHash>, standing: Option<&Health>) -> String {
    let mut text = described(code, factory);
    if let Some(standing) = standing {
        text.push_str(&format!(" · {}", health(standing)));
    }
    text
}

fn home(plugin: &PluginUnit, unreadable: bool) -> String {
    let mut text = match &plugin.home.code {
        Some(state) => home_state(state).into_owned(),
        None if unreadable => format!("cannot read {}", code(enco_core::PLUGINS_DIRECTORY)),
        None => "no directory".into(),
    };
    if let Some(settings) = super::settings(plugin.home.settings) {
        text.push_str(&format!("; {settings}"));
    }
    text
}

fn instructions_home(file: &InstructionsFile, unit: &InstructionsUnit, unreadable: bool) -> String {
    match &unit.home {
        Some(state) => home_state(state).into_owned(),
        None if unreadable && matches!(file, InstructionsFile::Profile(_)) => {
            format!("cannot read {}", code(enco_core::PROFILES_DIRECTORY))
        }
        None => "no file".into(),
    }
}

fn control_plane(out: &mut String, status: &Status) {
    let control = &status.node.execution.control_plane;
    let latest = match control.registration {
        Some(latest) => format!("latest registration {latest}"),
        None => "no registration".into(),
    };
    out.push_str(&format!(
        "\n## Control plane\n\n{} · Space version {} · applied through entry {} · {latest} · this node at registration {}\n",
        match status.node.unavailable() {
            None => "Running",
            Some(Unavailable::Stopped { .. }) => "Stopped",
            Some(_) => "Out of reach",
        },
        control.space,
        control.applied,
        status.development.followed,
    ));
    out.push_str(&format!("\nNodes:\n{}", link::members(status)));
}

fn node(out: &mut String, status: &Status, timezone: Tz) {
    let node = &status.node;
    out.push_str(&format!(
        "\n## Node\n\nHost {} ({}) · safe mode {}\n",
        node.build.version,
        code(&node.build.revision),
        if node.execution.safe_mode {
            "on"
        } else {
            "off"
        }
    ));
    sessions(out, status);
    let channels: Vec<_> = node
        .channels
        .iter()
        .map(|channel| {
            let state = match channel.state {
                ChannelState::Opening { .. } => "opening",
                ChannelState::Running => "running",
                ChannelState::Stopped { .. } => "stopped",
                ChannelState::Duplicate { .. } => "duplicate",
                ChannelState::AwaitingSecret { .. } => "awaiting a secret",
            };
            format!("{} {state}", code(&channel.name))
        })
        .collect();
    if !channels.is_empty() {
        out.push_str(&format!("Channels: {}\n", channels.join(" · ")));
    }
    for channel in &node.channels {
        let name = code(&channel.name);
        match &channel.state {
            ChannelState::Opening {
                retrying: Some(failure),
            } => out.push_str(&format!(
                "- {name} retries opening after: {}\n",
                failure.reason
            )),
            ChannelState::Stopped {
                failure: Some(failure),
            } => out.push_str(&format!("- {name} stopped: {}\n", failure.reason)),
            ChannelState::Duplicate { owner } => out.push_str(&format!(
                "- {name}: its account is already owned by channel {}\n",
                code(owner)
            )),
            ChannelState::AwaitingSecret { secret } => out.push_str(&format!(
                "- {name} opens once the secret {} has a value on this node\n",
                code(secret)
            )),
            ChannelState::Opening { retrying: None }
            | ChannelState::Running
            | ChannelState::Stopped { failure: None } => {}
        }
        for status in &channel.recent_failures {
            let failure = &status.settlement;
            let outcome = match &failure.outcome {
                Settlement::Ok => "ok".into(),
                Settlement::Failed { failure } => format!("failed: {}", failure.message),
                Settlement::Unknown { failure } => format!("unknown: {}", failure.message),
            };
            out.push_str(&format!(
                "- {} · Session {} · target {}: {outcome}\n",
                local_time(failure.at, timezone),
                code(&status.session.name),
                code(&failure.delivery.target)
            ));
        }
    }
}

fn sessions(out: &mut String, status: &Status) {
    let mut sessions = status
        .node
        .execution
        .sessions
        .iter()
        .filter(|session| !session.archived())
        .peekable();
    if sessions.peek().is_some() {
        out.push_str("\nSessions:\n");
    }
    for session in sessions {
        let line = match session {
            Located::Here(here) => session_here(here),
            // A root another node holds has no profile, directory or Run to show here.
            Located::Elsewhere(root) => {
                let removed = if root.holder.removed {
                    ", which was removed from the Space"
                } else {
                    ""
                };
                format!(
                    "- {} · held by {}{removed}\n",
                    code(&root.name),
                    code(&root.holder.name)
                )
            }
        };
        out.push_str(&line);
    }
}

fn session_here(status: &SessionStatus) -> String {
    let state = if status.stopped.is_some() {
        "stopped".into()
    } else if status.running {
        "running".into()
    } else if let Some(pos) = status.waiting {
        format!("waiting for a slot (#{pos})")
    } else {
        "idle".into()
    };
    format!(
        "{}- {} · profile {} · {} · {state}\n",
        "  ".repeat(status.session.name.depth() as usize),
        code(&status.session.name),
        code(status.session.profile.as_str()),
        code(status.session.working_dir.path_str())
    )
}
