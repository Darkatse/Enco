//! Accepted changes and the runtime references they own.
use crate::{
    CallId, ConfigGeneration, ContentHash, DateTime, GenerationId, GenerationRecord, Origin,
    PluginCode, PluginId, PluginName, Reason, RegistrationId, SessionId, Utc,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One accepted external change, also the unit of owner rollback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistrationRecord {
    /// Structural commit order, independent of wall clocks.
    pub id: RegistrationId,
    /// Caller responsible for this accepted change.
    pub initiator: Initiator,
    /// Name versions written only when an identity acquires, changes or releases its name.
    pub names: BTreeMap<PluginId, RegisteredName>,
    /// Code activations written by this change, independently of name changes.
    pub code: BTreeMap<PluginId, RegisteredCode>,
    /// Observation time for display.
    pub created_at: DateTime<Utc>,
}

/// One registration with the content it brought: what a Space records when it accepts the change.
///
/// The record and its content say some things twice, and a value holds only content that agrees
/// with its record: the generations and the configuration carry the record's number, and the
/// generations are exactly those the record activates, one for a plugin, in plugin order. Bytes
/// a generation reuses were named by an earlier registration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RegistrationParts")]
pub struct Registration {
    record: RegistrationRecord,
    generations: Vec<GenerationRecord>,
    configuration: Option<ConfigGeneration>,
}

#[derive(Deserialize)]
struct RegistrationParts {
    record: RegistrationRecord,
    generations: Vec<GenerationRecord>,
    configuration: Option<ConfigGeneration>,
}

/// Content that disagrees with the registration record it was put with.
#[derive(Debug, thiserror::Error)]
pub enum MismatchedContent {
    /// A generation carries another registration's number.
    #[error("registration {registration} cannot bring {generation}")]
    Generation {
        /// The registration the content was put with.
        registration: RegistrationId,
        /// The generation that names another one.
        generation: GenerationId,
    },
    /// Two generations are for one plugin.
    #[error("registration {registration} brings two generations for plugin {plugin}")]
    Repeated {
        /// The registration the content was put with.
        registration: RegistrationId,
        /// The plugin with two generations.
        plugin: PluginId,
    },
    /// A generation is for a plugin whose generation the record does not activate.
    #[error(
        "registration {registration} brings a generation for plugin {plugin} without activating it"
    )]
    Unactivated {
        /// The registration the content was put with.
        registration: RegistrationId,
        /// The plugin whose generation nothing activates.
        plugin: PluginId,
    },
    /// The record activates a generation that the content lacks.
    #[error(
        "registration {registration} activates a generation for plugin {plugin} without bringing it"
    )]
    Missing {
        /// The registration the content was put with.
        registration: RegistrationId,
        /// The plugin whose generation is missing.
        plugin: PluginId,
    },
    /// The configuration carries another registration's number.
    #[error(
        "registration {registration} cannot bring the configuration of registration {configuration}"
    )]
    Configuration {
        /// The registration the content was put with.
        registration: RegistrationId,
        /// The registration the configuration names.
        configuration: RegistrationId,
    },
    /// A generation reuses bytes of a registration that is not an earlier one.
    #[error(
        "registration {registration} cannot reuse bytes of registration {based_on} for plugin {plugin}"
    )]
    Basis {
        /// The registration the content was put with.
        registration: RegistrationId,
        /// The plugin whose generation reuses the bytes.
        plugin: PluginId,
        /// The registration it says named them.
        based_on: RegistrationId,
    },
}

impl Registration {
    /// Put an accepted change together with the generations and the configuration it brought.
    pub fn new(
        record: RegistrationRecord,
        mut generations: Vec<GenerationRecord>,
        configuration: Option<ConfigGeneration>,
    ) -> Result<Self, MismatchedContent> {
        let registration = record.id;
        let mut brought = BTreeSet::new();
        for generation in &generations {
            if generation.id.registration != registration {
                return Err(MismatchedContent::Generation {
                    registration,
                    generation: generation.id,
                });
            }
            let plugin = generation.id.plugin;
            if !brought.insert(plugin) {
                return Err(MismatchedContent::Repeated {
                    registration,
                    plugin,
                });
            }
            // Whoever traces reused bytes to the registration that named them steps to an
            // earlier registration each time, and so arrives.
            if let Origin::Settings { based_on, .. } = generation.origin
                && based_on >= registration
            {
                return Err(MismatchedContent::Basis {
                    registration,
                    plugin,
                    based_on,
                });
            }
        }
        let activated: BTreeSet<PluginId> = record
            .code
            .iter()
            .filter(|(_, code)| matches!(code, RegisteredCode::Generation))
            .map(|(plugin, _)| *plugin)
            .collect();
        if let Some(&plugin) = brought.difference(&activated).next() {
            return Err(MismatchedContent::Unactivated {
                registration,
                plugin,
            });
        }
        if let Some(&plugin) = activated.difference(&brought).next() {
            return Err(MismatchedContent::Missing {
                registration,
                plugin,
            });
        }
        if let Some(configuration) = &configuration
            && configuration.registration != registration
        {
            return Err(MismatchedContent::Configuration {
                registration,
                configuration: configuration.registration,
            });
        }
        generations.sort_by_key(|generation| generation.id.plugin);
        Ok(Self {
            record,
            generations,
            configuration,
        })
    }

    /// The registration's number.
    pub fn id(&self) -> RegistrationId {
        self.record.id
    }

    /// The accepted change.
    pub fn record(&self) -> &RegistrationRecord {
        &self.record
    }

    /// The plugin generations it brought, in plugin order.
    pub fn generations(&self) -> &[GenerationRecord] {
        &self.generations
    }

    /// The configuration it brought, when its configuration intent changed.
    pub fn configuration(&self) -> Option<&ConfigGeneration> {
        self.configuration.as_ref()
    }

    /// The accepted change, the generations it brought in plugin order, and its configuration.
    pub fn into_parts(
        self,
    ) -> (
        RegistrationRecord,
        Vec<GenerationRecord>,
        Option<ConfigGeneration>,
    ) {
        (self.record, self.generations, self.configuration)
    }
}

impl TryFrom<RegistrationParts> for Registration {
    type Error = MismatchedContent;

    fn try_from(parts: RegistrationParts) -> Result<Self, Self::Error> {
        Self::new(parts.record, parts.generations, parts.configuration)
    }
}

/// Provenance of an accepted change; Agent reasoning remains in its Session log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Initiator<S = SessionId> {
    /// An explicit owner command.
    Owner {
        /// The owner's explanation, if any.
        reason: Option<Reason>,
    },
    /// The host: the initial registration, or naming the factory plugins a later host ships.
    Host,
    /// A tool call made by an Agent.
    Agent {
        /// Session containing the reasoning and tool invocation.
        session: S,
        /// Invocation which requested registration.
        call: CallId,
        /// Explanation given before changing registered behavior.
        reason: Reason,
    },
}

impl<S> Initiator<S> {
    /// The caller's explanation; host changes have no caller-provided reason.
    pub fn reason(&self) -> Option<&Reason> {
        match self {
            Self::Owner { reason } => reason.as_ref(),
            Self::Agent { reason, .. } => Some(reason),
            Self::Host => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Initiator, MismatchedContent, RegisteredCode, Registration, RegistrationRecord};
    use crate::{
        ConfigGeneration, ContentHash, GenerationId, GenerationRecord, Origin, PluginId,
        PluginSettings, RegistrationId, Utc,
    };

    #[test]
    fn a_registration_holds_only_content_that_agrees_with_its_record() {
        let mut plugins = [PluginId::new(), PluginId::new(), PluginId::new()];
        plugins.sort();
        let [built, configured, factory] = plugins;
        let artifact = ContentHash::of(b"component");
        let record = RegistrationRecord {
            id: RegistrationId(4),
            initiator: Initiator::Host,
            names: [].into(),
            code: [
                (built, RegisteredCode::Generation),
                (configured, RegisteredCode::Generation),
                (factory, RegisteredCode::Factory),
            ]
            .into(),
            created_at: Utc::now(),
        };
        let generation = |registration, plugin| GenerationRecord {
            id: GenerationId {
                registration: RegistrationId(registration),
                plugin,
            },
            settings: PluginSettings::default(),
            origin: Origin::Factory,
        };
        let configuration = |registration| ConfigGeneration {
            registration: RegistrationId(registration),
            source: artifact,
            document: serde_json::json!({}),
        };
        let new = |generations, configuration| {
            Registration::new(record.clone(), generations, configuration)
        };

        // The same content in another order is the same registration.
        let brought = new(
            vec![generation(4, configured), generation(4, built)],
            Some(configuration(4)),
        )
        .unwrap();
        assert_eq!(brought.generations()[0].id.plugin, built);
        let json = serde_json::to_value(&brought).unwrap();
        assert_eq!(
            serde_json::from_value::<Registration>(json).unwrap(),
            brought
        );

        let both = || vec![generation(4, built), generation(4, configured)];
        assert!(matches!(
            new(vec![generation(3, built), generation(4, configured)], None),
            Err(MismatchedContent::Generation { .. })
        ));
        assert!(matches!(
            new(vec![generation(4, built), generation(4, built)], None),
            Err(MismatchedContent::Repeated { plugin, .. }) if plugin == built
        ));
        let mut unactivated = both();
        unactivated.push(generation(4, factory));
        assert!(matches!(
            new(unactivated, None),
            Err(MismatchedContent::Unactivated { plugin, .. }) if plugin == factory
        ));
        assert!(matches!(
            new(vec![generation(4, built)], None),
            Err(MismatchedContent::Missing { plugin, .. }) if plugin == configured
        ));
        assert!(matches!(
            new(both(), Some(configuration(5))),
            Err(MismatchedContent::Configuration { .. })
        ));
        // Reused bytes come from an earlier registration, never from this one or a later one.
        let reusing = |based_on| {
            let mut generations = both();
            generations[0].origin = Origin::Settings {
                based_on: RegistrationId(based_on),
                artifact,
            };
            new(generations, None)
        };
        assert!(reusing(3).is_ok());
        for based_on in [4, 5] {
            assert!(matches!(
                reusing(based_on),
                Err(MismatchedContent::Basis { plugin, .. }) if plugin == built
            ));
        }
        // Decoding goes through the same check.
        let mut json = serde_json::to_value(&brought).unwrap();
        json["generations"].as_array_mut().unwrap().pop();
        assert!(serde_json::from_value::<Registration>(json).is_err());
    }
}

/// One accepted name change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredName {
    /// Directory and routing name, or no name after removal.
    pub name: Option<PluginName>,
}

/// The code one registration activated for a plugin.
///
/// It is intent, the same on every node: it names no factory bytes, which each node takes from
/// its own host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RegisteredCode {
    /// The generation this registration brought; its origin says what it runs.
    Generation,
    /// The host's factory code run as itself, with empty settings: the registration chose to
    /// follow it.
    Factory,
}

/// The owner's choice of code source, independent of the resulting component bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CodeIntent {
    /// Build and maintain the source directory in the home.
    Directory {
        /// Content-addressed source tree owned by the store.
        source: ContentHash,
    },
    /// Follow the implementation supplied by the host.
    Factory,
}

impl CodeIntent {
    /// The code intent a registration chose for a plugin; new settings choose none.
    ///
    /// `brought` is the origin of the generation the registration brought for it, absent when it
    /// activated factory code itself, which is choosing to follow factory code.
    pub fn chosen(brought: Option<&Origin>) -> Option<Self> {
        match brought {
            None | Some(Origin::Factory) => Some(Self::Factory),
            Some(Origin::Directory { source, .. }) => Some(Self::Directory { source: *source }),
            Some(Origin::Settings { .. } | Origin::FactorySettings) => None,
        }
    }
}

/// One node's mutable references for a plugin, owned exclusively by the registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginRecord {
    /// Immutable installation identity; names may change or be reused.
    pub id: PluginId,
    /// This identity's current name row, including a row recording removal.
    pub named_by: Option<RegistrationId>,
    /// Code used for new calls; absence means the plugin is stopped.
    pub active: Option<PluginActivation>,
    /// Retained healthy code available for mechanical recovery.
    pub rollback_target: Option<PluginActivation>,
}

/// A plugin's current or retained code on this node, with the registration that wrote it.
///
/// A reference names the factory bytes it runs, because they are this node's fact: a later host
/// ships others, and the reference then moves to them without a registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PluginActivation {
    /// The generation a registration brought, written by that registration.
    Generation {
        /// The registration that brought the generation and wrote this reference.
        registration: RegistrationId,
        /// Content address of the factory code it runs with, when the generation follows the
        /// host; absent when its registration named its bytes.
        factory: Option<ContentHash>,
    },
    /// A host's factory code, run as itself with empty settings.
    Factory {
        /// Content address of the embedded component.
        artifact: ContentHash,
        /// The registration that chose it; absent when no registration did, as when mechanical
        /// recovery reached it.
        registration: Option<RegistrationId>,
    },
}

impl PluginActivation {
    /// The plugin's code it names.
    pub fn code(self) -> PluginCode {
        match self {
            Self::Generation {
                registration,
                factory,
            } => PluginCode::Generation {
                registration,
                factory,
            },
            Self::Factory { artifact, .. } => PluginCode::Factory { artifact },
        }
    }

    /// The registration that wrote it; absent only for factory code reached by recovery.
    pub fn registration(self) -> Option<RegistrationId> {
        match self {
            Self::Generation { registration, .. } => Some(registration),
            Self::Factory { registration, .. } => registration,
        }
    }

    /// The same reference on the factory code of another host; absent when it names bytes a
    /// registration brought, which no host changes.
    ///
    /// Only the bytes change: the registration that wrote it, and with it the settings it runs
    /// with, stay.
    pub fn on_factory(self, artifact: ContentHash) -> Option<Self> {
        match self {
            Self::Generation {
                registration,
                factory: Some(_),
            } => Some(Self::Generation {
                registration,
                factory: Some(artifact),
            }),
            Self::Generation { factory: None, .. } => None,
            Self::Factory { registration, .. } => Some(Self::Factory {
                artifact,
                registration,
            }),
        }
    }
}
