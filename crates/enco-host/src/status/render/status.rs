//! The document that `self_status` returns.
//!
//! What needs attention comes first, then the layers of every unit, then recent
//! registrations, the control plane, the secrets, the environment, Sessions and channels.
use super::{cell, code, environment, health, history, home_state, location, member, path, step};
use crate::{
    channel::ChannelState,
    clock::local_time,
    development::{InstructionsUnit, PluginUnit},
    link::{LinkState, is_connected},
    status::{CallStep, Status, Step},
};
use enco_core::{
    ContentHash, Health, InstructionsFile, IntentPath, NodeId, NodeName, PluginCode,
    RegistrationId, SessionRecord, Settlement, Tz,
};
use enco_kernel::{
    Activation, ActorState, Elsewhere, HolderAbsence, Place, Running, SessionStatus, described,
};
use std::collections::BTreeMap;

impl Status {
    /// The status as the Markdown document `self_status` shows.
    ///
    /// `node` names this node when whoever reads it is on another.
    pub fn document(&self, node: Option<&NodeName>) -> String {
        let timezone = self.node.execution.timezone;
        let mut out = String::from("# Enco status\n\n");
        member::needs_attention(&mut out, &self.attention(), node);
        out.push_str(&format!(
            "\n## Plugins, configuration, instructions and README\n\nPaths are relative to {}. Those under `node/` are this node's own: it registers them by itself, as `<node>:<number>`, and no other node holds them.\n\n| Path | Running | Registered | Home |\n|---|---|---|---|\n",
            location(&self.node.member.host.home)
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
        let member = &self.node.member;
        let followed = format!(" · this node at registration {}", self.development.followed);
        member::control_plane(&mut out, member, timezone, &followed);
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

fn this_node(out: &mut String, status: &Status, timezone: Tz) {
    let node = &status.node;
    let safe_mode = if node.execution.safe_mode {
        " · safe mode on"
    } else {
        " · safe mode off"
    };
    member::node(out, &node.member, safe_mode);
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
    let links = &status.node.member.space.links;
    let timezone = status.node.execution.timezone;
    for SessionStatus {
        session,
        place,
        holder_absence,
    } in sessions
    {
        let place = match place {
            Place::Here(actor) => activity(actor),
            Place::Elsewhere(elsewhere) => {
                whereabouts(session, elsewhere, holder_absence.as_ref(), links, timezone)
            }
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
    is_connected(links, session.binding.node)
}

/// Where `session` is, which another node holds, how that node is absent, and how far this node's
/// copy goes once no more arrives.
pub(super) fn whereabouts(
    session: &SessionRecord,
    elsewhere: &Elsewhere,
    absence: Option<&HolderAbsence>,
    links: &BTreeMap<NodeId, LinkState>,
    timezone: Tz,
) -> String {
    let Elsewhere { holder, copy, .. } = elsewhere;
    let connected = connected(session, links);
    let mut text = format!("on {}", code(&holder.name));
    if holder.removed {
        text.push_str(", which was removed from the Space");
    } else if let Some(absence) = absence {
        text.push_str(&format!(
            ", out of contact since {}",
            local_time(absence.holder.since, timezone)
        ));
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
