//! The document that `self_status` returns.
//!
//! What needs attention comes first, then the layers of every unit, then recent
//! registrations, the control plane, the secrets, the environment, Sessions and channels.
use super::{
    cell, code, environment, health, history, home_state, link, location, next, path, situations,
    step,
};
use crate::{
    channel::ChannelState,
    clock::local_time,
    development::{InstructionsUnit, PluginUnit},
    link::LinkState,
    status::{CallStep, Status, Step},
};
use enco_core::{
    ContentHash, Health, InstructionsFile, IntentPath, NodeId, NodeName, PluginCode,
    RegistrationId, SessionRecord, Settlement, Tz,
};
use enco_kernel::{
    Activation, ActorState, Elsewhere, Place, Running, SessionStatus, Unavailable, described,
};
use std::collections::BTreeMap;

impl Status {
    /// The status as the Markdown document `self_status` shows.
    ///
    /// `node` names this node when whoever reads it is on another.
    pub fn document(&self, node: Option<&NodeName>) -> String {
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
                    next(&situation.next, node)
                ));
            }
        }
        out.push_str(&format!(
            "\n## Plugins, configuration, instructions and README\n\nPaths are relative to {}. Those under `node/` are this node's own: it registers them by itself, as `<node>:<number>`, and no other node holds them.\n\n| Path | Running | Registered | Home |\n|---|---|---|---|\n",
            location(&self.node.home)
        ));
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
            .map(|call| step(&Step::Call(call), node))
            .collect();
        if !more.is_empty() {
            out.push_str(&format!("\nMore: {}.\n", more.join("; ")));
        }
        control_plane(&mut out, self);
        out.push_str("\n## Secrets\n\n");
        out.push_str(&self.node.secrets.document());
        out.push_str("\n## Environment\n\n");
        out.push_str(&environment::document(&self.node.environment));
        this_node(&mut out, self, timezone);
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
    let mut text = match (&registered.plugin.selected, &registered.plugin.here) {
        (_, Some(here)) => code_cell(
            here.reference.code(),
            plugin.factory(),
            here.health.as_ref(),
        ),
        (Some(selection), None) => format!(
            "registration {} · follows the host, which ships no factory code for it",
            selection.registration
        ),
        (None, None) => "not registered".into(),
    };
    if registered.another_sdk {
        text.push_str(" · another SDK");
    }
    text
}

/// Selected code as a cell: the registration that last changed it, or factory code and whose it
/// is, and its health on this node.
fn selected(activation: &Activation, factory: Option<ContentHash>) -> String {
    code_cell(
        activation.reference.code(),
        factory,
        activation.health.as_ref(),
    )
}

fn code_cell(code: PluginCode, factory: Option<ContentHash>, tried: Option<&Health>) -> String {
    let mut text = described(code, factory);
    if let Some(tried) = tried {
        text.push_str(&format!(" · {}", health(tried)));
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
        "\n## Control plane\n\n{} · Space version {} · {latest} · this node at registration {}\n",
        match status.node.unavailable() {
            None => "Running",
            Some(Unavailable::Stopped { .. }) => "Stopped",
            Some(_) => "Out of reach",
        },
        control.space,
        status.development.followed,
    ));
    out.push_str(&format!("\nNodes:\n{}", link::members(status)));
}

fn this_node(out: &mut String, status: &Status, timezone: Tz) {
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
        .filter(|status| status.session.archived_at.is_none())
        .peekable();
    if sessions.peek().is_some() {
        out.push_str("\nSessions:\n");
    }
    let (links, timezone) = (status.node.others.links(), status.node.execution.timezone);
    for SessionStatus { session, place } in sessions {
        let place = match place {
            Place::Here(actor) => activity(actor),
            Place::Elsewhere(elsewhere) => whereabouts(session, elsewhere, links, timezone),
        };
        out.push_str(&format!(
            "{}- {} · profile {} · {} · {place}\n",
            "  ".repeat(session.name.depth() as usize),
            code(&session.name),
            code(session.profile.as_str()),
            code(session.working_dir.path_str())
        ));
    }
}

/// What a Session's actor on this node is doing.
fn activity(actor: &ActorState) -> String {
    match actor {
        ActorState::Stopped { .. } => "stopped".into(),
        ActorState::Running => "running".into(),
        ActorState::Leaving { to } => format!("leaving for {}", code(to)),
        ActorState::Waiting { position } => format!("waiting for a slot (#{position})"),
        ActorState::Idle => "idle".into(),
    }
}

/// Whether this node is connected with the one that holds `session`, another than this.
pub(super) fn connected(session: &SessionRecord, links: &BTreeMap<NodeId, LinkState>) -> bool {
    links.get(&session.binding.node) == Some(&LinkState::Connected)
}

/// Where `session` is, which another node holds, and how far this node's copy goes once no more
/// arrives.
pub(super) fn whereabouts(
    session: &SessionRecord,
    elsewhere: &Elsewhere,
    links: &BTreeMap<NodeId, LinkState>,
    timezone: Tz,
) -> String {
    let Elsewhere { holder, copy, .. } = elsewhere;
    let connected = connected(session, links);
    let mut text = format!("on {}", code(&holder.name));
    if holder.removed {
        text.push_str(", which was removed from the Space");
    } else if !connected {
        text.push_str(", not connected");
    }
    if holder.removed || !connected || copy.stopped.is_some() {
        match copy.until {
            Some(until) => {
                text.push_str(&format!(
                    "; the copy here ends at {}",
                    local_time(until, timezone)
                ));
            }
            None => text.push_str("; nothing of it is here yet"),
        }
    }
    text
}
