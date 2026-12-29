//! The situations that need attention, as facts without prose.
//!
//! Each kind carries only the facts that describe it; `attention` decides which situations arise,
//! and the renderer words them.
use super::{MissingSecret, Steps};
use crate::{
    development::{EntryError, FollowFailure},
    link::NotServed,
};
use enco_core::{
    ContentHash, Failure, HoldObstacle, IntentPath, NodeName, PluginActivation, PluginName,
    RegistrationId, RegistrationRef, RelayUrl,
};
use enco_kernel::{
    Cause, ChangedBy, DeclinedAlignment, HeldUp, MisnamedNodes, RegistryError, RemovedNode,
    SettingsError, Unavailable, UnservedUse,
};
use serde::{Serialize, Serializer};

fn message<S: Serializer>(failure: &&RegistryError, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(failure)
}

/// One situation that needs attention, with the steps to take next.
#[derive(Serialize)]
pub struct Attention<'a> {
    /// What the situation is, with its facts; in JSON they sit beside `next`.
    #[serde(flatten)]
    pub kind: AttentionKind<'a>,
    /// What to do about it.
    pub next: Steps,
}

/// The kind of situation, with only the facts that describe it.
///
/// Fact templates receive only this value, so they cannot infer prose from the steps.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttentionKind<'a> {
    /// A plugin directory, a file of standing instructions or a unit of the node's own intent
    /// in the home that no registration holds.
    New {
        /// The plugin directory or the file.
        path: IntentPath,
    },
    /// The home has unregistered changes to code, configuration, standing instructions or the
    /// node's own intent.
    Unregistered {
        /// The configuration file, the plugin directory or the instructions file that changed.
        path: IntentPath,
        /// The latest registration of the path's scope, which the home is compared with.
        registration: RegistrationRef,
    },
    /// Source changed, and only a build can tell whether its code did.
    Unbuilt {
        /// The plugin directory whose source changed.
        path: IntentPath,
        /// The latest registration, which the home is compared with.
        registration: RegistrationRef,
    },
    /// A registered plugin's directory was deleted from the home, and the deletion is not
    /// registered.
    Removed {
        /// The deleted plugin directory.
        path: IntentPath,
        /// Registration that registered the deleted source.
        registration: RegistrationId,
        /// Whether the plugin still serves calls.
        running: bool,
        /// Whether the host has factory code for the plugin, which runs once the removal is
        /// registered.
        factory: bool,
    },
    /// A registered file, of standing instructions or of the node's own intent, was deleted
    /// from the home.
    ///
    /// The deletion is not registered, so the file's content stays registered.
    FileRemoved {
        /// The deleted file.
        path: IntentPath,
        /// Registration that registered the content.
        registration: RegistrationRef,
    },
    /// The registered code failed, and the plugin was rolled back to earlier code.
    RolledBack {
        /// The plugin directory.
        path: IntentPath,
        /// The earlier code that runs.
        running: PluginActivation,
        /// The registered code, which failed.
        registered: PluginActivation,
        /// The failure, by what the failed generation introduced.
        cause: GenerationFailure<'a>,
        /// This host's factory code for the plugin, absent when it ships none; factory code
        /// either side runs is this host's when it is this.
        factory: Option<ContentHash>,
    },
    /// What runs for the plugin differs from what is registered in one respect.
    Diverged {
        /// The plugin directory.
        path: IntentPath,
        /// How what runs differs.
        divergence: Divergence<'a>,
        /// This host's factory code for the plugin, absent when it ships none.
        factory: Option<ContentHash>,
    },
    /// The plugin serves no calls.
    Stopped {
        /// The plugin directory.
        path: IntentPath,
        /// Why it serves no calls.
        cause: StopCause<'a>,
        /// This host's factory code for the plugin, absent when it ships none.
        factory: Option<ContentHash>,
    },
    /// This host reserves the name and ships factory code for it, and no registration has
    /// chosen it, so nothing runs under the name.
    ///
    /// The next registration of the home carries it; a rejection of that registration names the
    /// cause.
    FactoryUnregistered {
        /// The plugin directory, absent from the home.
        path: IntentPath,
    },
    /// A registration made the plugin follow the host, and this host ships no factory code
    /// for it; only the owner changes that, by running a host that ships it.
    FactoryNotShipped {
        /// The plugin directory.
        path: IntentPath,
        /// The registration that made it follow the host.
        registration: RegistrationId,
        /// The code it keeps running; absent when nothing runs.
        running: Option<PluginActivation>,
    },
    /// Plugins keep running another host's factory code, because moving them to this host's
    /// would break what the running configuration uses.
    ///
    /// Every catch-up evaluates the move again.
    AlignmentDeclined {
        /// The plugins, by the names they run under, and why the move was declined.
        declined: &'a DeclinedAlignment,
    },
    /// The running `config.toml` is not the registered one, as after a rollback.
    ConfigurationDiverged {
        /// Registration of the configuration that runs.
        running: RegistrationId,
        /// Registration of the configuration the latest registrations selected.
        registered: RegistrationId,
    },
    /// A configured use cannot be served, for a reason other than its plugin being unable to run.
    UnservedUse {
        /// The use, the endpoint it names, and why it cannot be served.
        usage: &'a UnservedUse,
    },
    /// A table of the running configuration that this host cannot interpret; what it configures
    /// stays stopped.
    InvalidTable {
        /// The table and what is wrong with it.
        error: &'a SettingsError,
    },
    /// A unit in the home holds no unregistered change, and the latest registration's content
    /// could not be written to it.
    HomeBehind {
        /// The configuration file, plugin directory or instructions file.
        path: IntentPath,
        /// The latest registration accepted.
        registration: RegistrationRef,
        /// Why its content could not be written here.
        failed: &'a FollowFailure,
    },
    /// A unit in the home holds unregistered changes, and another registration changed it since
    /// the home last followed it.
    Conflicted {
        /// The configuration file, plugin directory or instructions file.
        path: IntentPath,
        /// Which registration last changed the unit, and who offered it.
        #[serde(flatten)]
        changed_by: &'a ChangedBy,
    },
    /// A unit in the home cannot be used as it is: its entry cannot be read, or what it holds
    /// cannot be registered. So it cannot be compared with what is registered.
    Unusable {
        /// The configuration file, the plugin directory or the instructions file.
        path: IntentPath,
        /// The file or directory that failed, and why.
        error: &'a EntryError,
    },
    /// The `plugins` directory cannot be listed, so no plugin's home layer is known.
    PluginsUnreadable {
        /// The file or directory that failed, and why.
        error: &'a EntryError,
    },
    /// The `profiles` directory cannot be listed, so the home layer of no profile's
    /// instructions is known.
    ProfilesUnreadable {
        /// Directory or entry that failed, and why.
        error: &'a EntryError,
    },
    /// This node stays on an earlier registration than the latest, after a try to move to what
    /// it would run by the latest failed.
    ///
    /// What it would run could not be put together here, was not admitted, or could not be
    /// written. It runs what it ran, standing instructions included. The registered layer is the latest
    /// registration all the same, and the home is compared with that.
    Behind {
        /// The registration this node has followed through, by which it runs.
        registration: RegistrationId,
        /// The registration it could not move to: the latest accepted when it last tried.
        latest: RegistrationId,
        /// Why the node stays; in JSON, its message.
        #[serde(serialize_with = "message")]
        reason: &'a RegistryError,
    },
    /// The owner turned safe mode on: only recovery tools are offered, and plugins with factory
    /// code run it.
    SafeMode,
    /// The control plane takes no command from this node.
    ///
    /// Creating or archiving a root Session, registering the shared intent, setting a Space
    /// secret, saving or changing a memory, having a node join, removing a member and changing who
    /// votes fail meanwhile. The Sessions here go on until the time this node was given is up.
    ControlPlaneUnavailable {
        /// Why the control plane takes no command from this node.
        unavailable: Unavailable,
    },
    /// While this voter is away nothing can be decided in the Space, though the others that vote
    /// are a majority: they do not reach one another without it.
    VoterIndispensable {
        /// The voter.
        node: &'a NodeName,
        /// The others that vote.
        others: Vec<NodeName>,
    },
    /// The Scheduler stopped after a failure, and reminders are not delivered.
    SchedulerStopped {
        /// The failure that stopped it.
        reason: &'a str,
    },
    /// This node reads a secret it cannot open; what reads it does not run, or fails its calls,
    /// until the owner sets it.
    SecretMissing {
        /// The secret, and what reads it.
        secret: &'a MissingSecret,
    },
    /// A Session stopped after a storage failure, and messages to it are rejected.
    SessionStopped {
        /// The Session's name.
        name: &'a str,
        /// The storage failure that stopped it.
        reason: &'a str,
    },
    /// This node's copy of a tree another node holds stopped, so what the Sessions of the tree do
    /// from then on is not seen here.
    CopyStopped {
        /// The name of the tree's root.
        root: &'a str,
        /// The node that holds the tree.
        holder: &'a str,
        /// Why the copy cannot advance.
        reason: &'a str,
    },
    /// Inputs for a tree another node holds were accepted here and have not reached that node.
    InputsHeldUp {
        /// The name of the tree's root.
        root: &'a str,
        /// The node that holds the tree.
        holder: &'a str,
        /// How many wait, and why.
        held_up: &'a HeldUp,
        /// Whether that node is absent, so another goes on with the tree if it stays so.
        holder_absent: bool,
    },
    /// The node that holds a tree is gone, and this one cannot go on with the tree though there is
    /// something to do in it.
    CannotGoOn {
        /// The name of the tree's root.
        root: &'a str,
        /// The node that holds the tree.
        holder: &'a str,
        /// What keeps this node from it.
        obstacle: &'a HoldObstacle,
    },
    /// Another node that is meant to be there all the time is out of contact with the Space.
    NodeAbsent {
        /// The node's name.
        node: &'a NodeName,
        /// Whether it only votes.
        only_votes: bool,
    },
    /// This node's record declares UDP ports it does not listen on.
    ///
    /// It listens where its record declared when Enco started, so the other members cannot dial
    /// it at these until Enco restarts.
    PortsUnbound {
        /// The ports, in ascending order.
        ports: &'a [u16],
    },
    /// This node's record declares a relay it does not serve, so the other members cannot use
    /// it.
    RelayNotServed {
        /// Where the record says the relay listens.
        url: &'a RelayUrl,
        /// Why this node does not serve it.
        why: &'a NotServed,
    },
    /// A node that was removed from the Space can still use values the Space holds, since it
    /// could open them when it was removed.
    ///
    /// It ends once the owner has set each secret anew or removed it.
    SecretsKnownToRemovedNode {
        /// The removed node, with the secrets it knows; never without one.
        removed: &'a RemovedNode,
        /// Whether a member has its name now, which is another node.
        name_taken: bool,
    },
    /// An entry of the registered `config.toml` names what is no full node of the Space, and is in
    /// effect on none of them.
    MisnamedNodes {
        /// The entry's table, and those names in it.
        entry: &'a MisnamedNodes,
    },
    /// Another node of the Space said of itself, when this status asked it, something that
    /// needs attention there.
    OtherNode {
        /// The node's name.
        node: &'a NodeName,
        /// What it said.
        says: Said<'a>,
    },
}

/// What another node said of itself that needs attention there.
///
/// Its sentences are that node's own, where "this node" and "this host" are the node that
/// said them.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Said<'a> {
    /// Its replica of the control plane stopped: it applies nothing more, later registrations and
    /// memories included, until Enco restarts there.
    ControlPlaneStopped {
        /// Why it stopped, as that node gives it.
        reason: &'a str,
    },
    /// It stays on an earlier registration after a try to move on failed.
    Behind {
        /// The registration it has followed through, by which it runs.
        registration: RegistrationId,
        /// The registration it could not move to: the latest accepted when it last tried.
        latest: RegistrationId,
        /// Why it could not, in its own words.
        reason: &'a str,
    },
    /// Not everything runs there as registered.
    NotAsRegistered {
        /// The lines of that node's own status that say what does not.
        lines: &'a [String],
    },
}

/// One way in which what runs for a plugin differs from what is registered.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Divergence<'a> {
    /// The plugin runs under a name from an earlier registration.
    Name {
        /// The name it runs under.
        running: &'a PluginName,
        /// The registered name.
        registered: &'a PluginName,
        /// Registration that gave the registered name.
        registration: RegistrationId,
    },
    /// The plugin runs code other than the registered code, which is not marked failed.
    Code {
        /// The code that runs.
        running: PluginActivation,
        /// The registered code.
        registered: PluginActivation,
    },
    /// The plugin runs settings other than the registered settings, which are not marked failed.
    Settings {
        /// The code that runs.
        running: PluginActivation,
        /// The registered code.
        registered: PluginActivation,
    },
    /// A registration removed the plugin, but mechanical recovery, such as an owner rollback,
    /// runs it again.
    Unregistered {
        /// The code that runs.
        running: PluginActivation,
        /// Registration that removed the plugin.
        removed_by: RegistrationId,
    },
}

/// A recorded failure of a generation, attributed by what the generation introduced on this
/// node.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GenerationFailure<'a> {
    /// The generation introduced code from a plugin directory.
    Code {
        /// The failure recorded for the generation.
        failure: &'a Failure,
    },
    /// The generation introduced new settings for code that runs without them: the bytes that
    /// run instead of it, or the host's factory code.
    Settings {
        /// The failure recorded for the generation.
        failure: &'a Failure,
    },
    /// The generation introduced new settings for the plugin's registered code, which is not
    /// what runs instead of it.
    ///
    /// Other code runs, or none, so the code and the settings failed together, and either may
    /// be at fault.
    CodeAndSettings {
        /// The failure recorded for the generation.
        failure: &'a Failure,
        /// The registration that registered the code.
        code: RegistrationId,
    },
    /// The generation runs this host's factory code, which only a change of host changes.
    ///
    /// It includes the same settings failing on this host's code after running on another's.
    Factory {
        /// The failure recorded for the generation.
        failure: &'a Failure,
    },
}

impl GenerationFailure<'_> {
    /// The failure recorded for the generation.
    pub fn failure(&self) -> &Failure {
        match self {
            Self::Code { failure }
            | Self::Settings { failure }
            | Self::CodeAndSettings { failure, .. }
            | Self::Factory { failure } => failure,
        }
    }
}

/// Why a plugin serves no calls.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StopCause<'a> {
    /// The registered code failed, and nothing earlier can run.
    Failed {
        /// The registered code, which failed.
        registered: PluginActivation,
        /// The failure, by what the failed generation introduced.
        cause: GenerationFailure<'a>,
    },
    /// Code is selected, but this host cannot serve it.
    Unavailable {
        /// The selected code.
        selected: PluginActivation,
        /// Why this host cannot serve it.
        causes: &'a [Cause],
    },
    /// Code is registered, but nothing is selected to run.
    NotRunning {
        /// The registered code.
        registered: PluginActivation,
    },
}
