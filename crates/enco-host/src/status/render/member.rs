//! What the status documents of a full node and of a witness share, and the document of a witness.
use super::{code, link, next, situations};
use crate::status::{Attention, MemberStatus, WitnessStatus};
use enco_core::{NodeName, Tz};
use enco_kernel::Unavailable;

impl WitnessStatus {
    /// The status as the Markdown document `enco status` shows on a witness, with times in
    /// `timezone`.
    pub fn document(&self, timezone: Tz) -> String {
        let mut out = String::from(
            "# Enco status\n\nThis node only votes: it has no Sessions, channels or secrets.\n\n",
        );
        needs_attention(&mut out, &self.attention(), None);
        control_plane(&mut out, &self.member, timezone, "");
        node(&mut out, &self.member, "");
        out
    }
}

/// How many situations need attention, then each with its next steps.
///
/// `node` names this node when whoever reads it is on another.
pub(super) fn needs_attention(
    out: &mut String,
    attention: &[Attention<'_>],
    node: Option<&NodeName>,
) {
    match attention.len() {
        0 => out.push_str("Nothing needs attention.\n"),
        1 => out.push_str("1 item needs attention.\n"),
        count => out.push_str(&format!("{count} items need attention.\n")),
    }
    if attention.is_empty() {
        return;
    }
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

/// The control plane as this node sees it, with the Space's nodes and times in `timezone`; `also`
/// ends its first line.
pub(super) fn control_plane(out: &mut String, status: &MemberStatus, timezone: Tz, also: &str) {
    let space = &status.space;
    let control = &space.control_plane;
    let latest = match control.registration {
        Some(latest) => format!("latest registration {latest}"),
        None => "no registration".into(),
    };
    out.push_str(&format!(
        "\n## Control plane\n\n{} · Space version {} · {latest}{also}\n",
        match space.unavailable() {
            None => "Running",
            Some(Unavailable::Stopped { .. }) => "Stopped",
            Some(_) => "Out of reach",
        },
        control.space,
    ));
    out.push_str(&format!("\nNodes:\n{}", link::members(status, timezone)));
}

/// The host that runs here; `also` ends the line.
pub(super) fn node(out: &mut String, status: &MemberStatus, also: &str) {
    let build = &status.host.build;
    out.push_str(&format!(
        "\n## Node\n\nHost {} ({}){also}\n",
        build.version,
        code(&build.revision),
    ));
}
