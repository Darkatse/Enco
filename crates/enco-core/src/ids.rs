use crate::{ChannelAccount, Epoch};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

macro_rules! id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(ulid::Ulid);
        impl $name {
            /// Allocate a globally unique identity, independent of ordering.
            #[expect(
                clippy::new_without_default,
                reason = "a default would allocate an identity where none was asked for"
            )]
            pub fn new() -> Self {
                Self(ulid::Ulid::generate())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl schemars::JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({ "type": "string" })
            }
        }

        impl FromStr for $name {
            type Err = ulid::DecodeError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                s.parse().map(Self)
            }
        }
    };
}
id!(SessionId, "Durable identity of a conversation and its Log.");
id!(EventId, "Input identity used for delivery deduplication.");
id!(RunId, "Identity of one Run of a Session.");
id!(
    RoundId,
    "Identity of a model request and its tool settlements."
);
id!(
    AttemptId,
    "Identity of one provider attempt, including failed attempts."
);
id!(
    CallId,
    "Host-assigned identity of one proposed tool invocation."
);
id!(ScheduleId, "Identity of a durable schedule.");
id!(MemoryId, "Identity of an editable memory.");
id!(NodeId, "Persistent identity of an Enco installation.");
id!(
    PluginId,
    "Persistent identity assigned when a plugin name is registered."
);
id!(
    CommandId,
    "Identity of one command to the control plane; every node finds its decision by it."
);

impl CommandId {
    /// The identity of the command that founds a Space.
    ///
    /// It is the same for every founding, so a node that founds its Space again after a crash
    /// repeats one command, and the Space is founded once.
    pub const FOUNDING: Self = Self(ulid::Ulid::nil());

    /// The identity of the command that creates the root a channel conversation starts.
    ///
    /// The conversation is one on `account`, and `replaces` is the Session it went to before, if it
    /// had one. A connection that crashed after the command was decided derives the same identity
    /// from the same conversation, and so finds the root it was given.
    pub fn conversation_root(
        account: &ChannelAccount,
        conversation: &str,
        replaces: Option<SessionId>,
    ) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key("enco command: root of a conversation");
        hash_id_in(&mut hasher, account, conversation);
        if let Some(replaces) = replaces {
            hasher.update(&replaces.0.to_bytes());
        }
        Self(derived(&hasher))
    }

    /// The identity of the command a tool call hands to the control plane.
    ///
    /// A call hands over at most one, so a Session that finds the call unsettled after a crash
    /// derives the same identity and reads how the command was decided.
    pub fn tool_call(call: CallId) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key("enco command: handed over by a tool call");
        hasher.update(&call.0.to_bytes());
        Self(derived(&hasher))
    }

    /// The identity of the command that the owner asks for in `update`, by its key, of the service
    /// brought through `account`: one update asks for at most one.
    ///
    /// Whichever node reads the update, and however often, what the owner asked for once is decided
    /// once.
    pub fn channel_update(account: &ChannelAccount, update: &str) -> Self {
        let mut hasher =
            blake3::Hasher::new_derive_key("enco command: asked for in a channel update");
        hash_id_in(&mut hasher, account, update);
        Self(derived(&hasher))
    }
}

/// Hash `id`, which the service that `account` is on gave to something there.
///
/// Each text enters as its digest, so where one ends and the next begins is fixed.
fn hash_id_in(hasher: &mut blake3::Hasher, account: &ChannelAccount, id: &str) {
    hasher.update(blake3::hash(account.as_str().as_bytes()).as_bytes());
    hasher.update(blake3::hash(id.as_bytes()).as_bytes());
}

/// An identity that is a function of what was hashed: every node derives the same one.
fn derived(hasher: &blake3::Hasher) -> ulid::Ulid {
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&hasher.finalize().as_bytes()[..16]);
    ulid::Ulid::from_bytes(bytes)
}

impl EventId {
    /// The identity of the reminder for one occurrence of a schedule.
    ///
    /// Every node and every retry derives the same identity from the same schedule and planned
    /// time, so the Inbox and the Log accept the occurrence once. The planned time, not the
    /// clock, decides it.
    pub fn reminder(schedule: ScheduleId, due_at: crate::DateTime<crate::Utc>) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(&schedule.0.to_bytes());
        hasher.update(&due_at.timestamp().to_le_bytes());
        hasher.update(&due_at.timestamp_subsec_nanos().to_le_bytes());
        let mut random = [0_u8; 16];
        random[6..].copy_from_slice(&hasher.finalize().as_bytes()[..10]);
        // The time part only orders identities; no schedule is due before 1970.
        let millis = u64::try_from(due_at.timestamp_millis()).unwrap_or(0);
        Self(ulid::Ulid::from_parts(millis, u128::from_be_bytes(random)))
    }

    /// The identity of the halt that the archive of `top` brings `top`.
    ///
    /// A Log ends with that halt, so it has one at most, and `top` names it.
    pub fn archive_halt(top: SessionId) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key("enco event: halt of an archive");
        hasher.update(&top.0.to_bytes());
        Self(derived(&hasher))
    }

    /// The identity that `halt`, which halts the subtree under `top`, has at `session`: its own at
    /// `top`, and one derived from it at each Session below.
    ///
    /// Whoever gives a Session of the subtree the halt derives the same identity, so the Inbox
    /// accepts it once however often it is given.
    pub fn halt_at(halt: EventId, top: SessionId, session: SessionId) -> Self {
        if session == top {
            return halt;
        }
        let mut hasher = blake3::Hasher::new_derive_key("enco event: halt passed down a subtree");
        hasher.update(&halt.0.to_bytes());
        hasher.update(&session.0.to_bytes());
        Self(derived(&hasher))
    }
}

impl EventId {
    /// The identity of the input that `update`, by its key, of the service brought through
    /// `account`: one update brings at most one.
    ///
    /// Whichever node reads the update, and however often, a Session takes what it brought once.
    pub fn of_channel_update(account: &ChannelAccount, update: &str) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key("enco event: brought by a channel update");
        hash_id_in(&mut hasher, account, update);
        Self(derived(&hasher))
    }

    /// The identity of the input that tells a Session how the command that `call` left running ended.
    ///
    /// It is the call's own: a call leaves at most one command running, and that ends once.
    pub fn of_background_command_end(call: CallId) -> Self {
        Self(call.0)
    }

    /// The identity of what `session` is told of a node that is gone in `absence`.
    ///
    /// Every node that tells it derives the same identity, so the Inbox accepts it once.
    pub fn of_absence(absence: crate::AbsenceId, session: SessionId) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key("enco event: an absence, told to a root");
        hasher.update(&absence.node.0.to_bytes());
        hasher.update(&absence.number.to_le_bytes());
        hasher.update(&session.0.to_bytes());
        Self(derived(&hasher))
    }

    /// The identity of what `session` is told on `node` itself, which is out of contact `since`
    /// then.
    pub fn of_lost_contact(
        node: NodeId,
        since: crate::DateTime<crate::Utc>,
        session: SessionId,
    ) -> Self {
        let mut hasher =
            blake3::Hasher::new_derive_key("enco event: contact lost, told on the node");
        hasher.update(&node.0.to_bytes());
        hasher.update(&since.timestamp_micros().to_le_bytes());
        hasher.update(&session.0.to_bytes());
        Self(derived(&hasher))
    }

    /// The identity of what the same Session is told once the node is back that this one says is
    /// away.
    pub fn once_back(self) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key("enco event: a node is back");
        hasher.update(&self.0.to_bytes());
        Self(derived(&hasher))
    }
}

impl RoundId {
    /// The full Round identity used to seed deterministic composition randomness.
    pub fn as_u128(self) -> u128 {
        self.0.into()
    }
}

/// A plugin generation's identity: the registration that gave the plugin settings, and the plugin.
///
/// The generation is those settings with the code the plugin then has registered. A registration
/// gives a plugin settings at most once, so every node derives the same identity from the same
/// registration. A configuration generation is identified by its registration alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GenerationId {
    /// Registration that gave the settings.
    pub registration: RegistrationId,
    /// Plugin whose history contains the generation.
    pub plugin: PluginId,
}

impl fmt::Display for GenerationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "plugin {} from registration {}",
            self.plugin, self.registration
        )
    }
}

/// Registry-global registration number; one accepted change may contain several generations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RegistrationId(pub u64);

impl RegistrationId {
    /// The number the registration after `latest` carries; registrations count from one.
    pub fn after(latest: Option<Self>) -> Self {
        Self(latest.map_or(1, |latest| latest.0 + 1))
    }
}

impl schemars::JsonSchema for RegistrationId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "RegistrationId".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "integer", "minimum": 1 })
    }
}

impl fmt::Display for RegistrationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The number of an entry in its Session's Log: they count from one, on through every hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Seq(pub u64);

/// Structural Log ordering; wall clocks never determine this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LogPos {
    /// The hold of the tree in which the entry was written.
    pub epoch: Epoch,
    /// The entry's number in the Log.
    pub seq: Seq,
}
