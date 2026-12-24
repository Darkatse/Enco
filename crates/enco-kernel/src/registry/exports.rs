use super::*;
use crate::{CompletionEndpoint, Endpoints, ListedSecret, OpenSecrets};
use admission::Admission;
use cause::unavailable_failure;
use state::State;
use std::collections::BTreeSet;

/// An invocation's immutable association between code and registry identity.
pub struct Export<T: ?Sized> {
    /// Exact code used for this invocation, a generation or factory code, and its plugin.
    pub code: CodeRef,
    /// Compiled adapter retained until this invocation ends.
    pub adapter: Arc<T>,
}

/// A composer generation paired with options accepted by that generation's schema.
pub struct BoundComposer {
    /// Exact code selected for this composition.
    pub export: Export<dyn Composer>,
    /// Normalized invocation options.
    pub options: ComposerOptions,
}

struct LoadedCode {
    code: CodeRef,
    source: CodeSource,
    /// The secrets the code reads; none when it is not loaded.
    secrets: BTreeSet<SecretName>,
    loaded: Result<Loaded, Vec<Cause>>,
}

/// The code that runs under one name in ordinary operation.
pub struct Active<'a> {
    /// Routing name.
    pub name: &'a PluginName,
    /// The running code.
    pub code: &'a CodeRef,
    /// How its code entered the registry.
    pub source: CodeSource,
    /// What it declared when it loaded, or why this host cannot serve it.
    pub loaded: Result<&'a Loaded, &'a [Cause]>,
}

/// Derived routing view. Holding it does not prevent the registry from publishing a new view.
pub struct Exports {
    plugins: BTreeMap<PluginName, Routes>,
    /// Each generation's health on this node, for calls bound before a rollback.
    health: BTreeMap<GenerationCode, Health>,
    /// The factory plugin that composes in safe mode.
    composer: PluginName,
    /// This node's name, which decides the endpoints in effect here.
    node_name: NodeName,
    /// The secrets store's publication this view was built from.
    open: Arc<OpenSecrets>,
    /// This host's factory code, by the plugin it is reserved for.
    factory: BTreeMap<PluginId, ContentHash>,
}

struct Routes {
    active: Option<LoadedCode>,
    factory: Option<LoadedCode>,
}

/// Code that has failed, and what its plugin runs now.
pub(crate) struct Failed<'a> {
    /// The generation that failed, with the code it ran.
    pub from: GenerationCode,
    /// The fault that marked the generation failed.
    pub failure: &'a Failure,
    /// What its plugin runs instead, absent when nothing can run.
    pub current: Option<PluginCode>,
    /// This host's factory code for the plugin, absent when it ships none.
    pub factory: Option<ContentHash>,
}

impl Exports {
    /// The recorded failure of code bound before it failed, with what its plugin runs now.
    ///
    /// Whether it failed is the health record's to say alone; nothing running in its place leaves
    /// `current` empty.
    pub(crate) fn failed(&self, code: &CodeRef) -> Option<Failed<'_>> {
        let generation = code.generation()?;
        let failure = self.health.get(&generation)?.failure()?;
        let plugin = generation.id.plugin;
        let current = self
            .plugins
            .values()
            .filter_map(|routes| routes.active.as_ref())
            .find(|active| active.code.plugin == plugin)
            .map(|active| active.code.code);
        let factory = self.factory.get(&plugin).copied();
        Some(Failed {
            from: generation,
            failure,
            current,
            factory,
        })
    }

    /// This host's factory code, by the plugin it is reserved for, whether or not it loaded.
    pub fn factory(&self) -> &BTreeMap<PluginId, ContentHash> {
        &self.factory
    }

    /// Each running plugin's tools, with the name the plugin runs under.
    pub(crate) fn tools(&self) -> Vec<(&PluginName, ToolSpec, Export<dyn crate::Tools>)> {
        let mut tools = Vec::new();
        for name in self.plugins.keys() {
            if let Some(Ok((active, loaded))) = self.selected(name, false)
                && let Some(exported) = &loaded.tools
            {
                tools.extend(exported.specs.iter().map(|spec| {
                    (
                        name,
                        spec.clone(),
                        Export {
                            code: active.code,
                            adapter: exported.adapter.clone(),
                        },
                    )
                }));
            }
        }
        tools
    }

    pub(crate) fn unavailable(&self) -> Vec<(String, Failure)> {
        self.plugins
            .keys()
            .filter_map(|name| {
                let failure = match self.selected(name, false) {
                    Some(Ok(_)) => return None,
                    Some(Err(causes)) => unavailable_failure(causes),
                    None => not_running(name),
                };
                Some((name.to_string(), failure))
            })
            .collect()
    }

    pub(super) fn loaded(
        &self,
        plugin: &PluginName,
    ) -> Option<Result<(CodeRef, &Loaded), &[Cause]>> {
        self.selected(plugin, false)
            .map(|selected| selected.map(|(selected, loaded)| (selected.code, loaded)))
    }

    /// Why nothing that runs here serves `usage`; none when its plugin does.
    pub(super) fn unserved(&self, usage: &Use) -> Option<Cause> {
        let plugin = self.loaded(usage.plugin());
        let plugin = plugin.map(|running| running.map(|(_, loaded)| loaded));
        usage.served_by(plugin).err()
    }

    /// Resolve the active mapper; connection settings were checked during registration.
    pub fn channel(&self, plugin: &PluginName) -> Result<Export<dyn Channel>, Failure> {
        let (selected, loaded) = match self.selected(plugin, false) {
            Some(Ok(selected)) => selected,
            Some(Err(causes)) => return Err(unavailable_failure(causes)),
            None => return Err(not_running(plugin)),
        };
        let adapter = loaded.channel.clone().ok_or_else(|| Failure {
            code: code::PLUGIN_UNAVAILABLE.into(),
            message: format!("plugin {plugin}: requires channel"),
            retryable: false,
        })?;
        Ok(Export {
            code: selected.code,
            adapter,
        })
    }

    /// Whether `endpoint` is in effect on this node; one that is not resolves to no code here.
    pub(super) fn in_effect(&self, endpoint: &Endpoint) -> bool {
        endpoint.in_effect_on(&self.node_name)
    }

    /// The candidates of `endpoints` in effect on this node, in the owner's order.
    ///
    /// There is none when the owner limits every candidate to other nodes, and
    /// [`Exports::elsewhere`] is then why nothing resolves.
    pub(crate) fn candidates<'p>(
        &self,
        endpoints: &'p Endpoints,
    ) -> impl Iterator<Item = &'p CompletionEndpoint> {
        endpoints
            .iter()
            .filter(|candidate| self.in_effect(&candidate.endpoint))
    }

    /// Why none of `endpoints` resolves to code here: the owner limits each to other nodes.
    pub(crate) fn elsewhere<'e>(
        &self,
        endpoints: impl IntoIterator<Item = &'e Endpoint>,
    ) -> Failure {
        let names: Vec<_> = endpoints
            .into_iter()
            .map(|endpoint| endpoint.name.as_str())
            .collect();
        let noun = if names.len() == 1 {
            "endpoint"
        } else {
            "endpoints"
        };
        Failure {
            code: code::ENDPOINT_ELSEWHERE.into(),
            message: format!(
                "{noun} {}: not in effect on {}, the node this runs on",
                names.join(", "),
                self.node_name
            ),
            retryable: false,
        }
    }

    /// Resolve a completion use, using the Round's fixed mode.
    pub fn completion(
        &self,
        endpoint: &Endpoint,
        safe_mode: bool,
    ) -> Result<Export<dyn Provider>, Failure> {
        self.export(endpoint, safe_mode, "completion", |loaded| {
            loaded.completion.clone()
        })
    }

    /// Resolve embedding at the start of one synchronization call.
    pub fn embedding(&self, endpoint: &Endpoint) -> Result<Export<dyn Embedding>, Failure> {
        self.export(endpoint, false, "embedding", |loaded| {
            loaded.embedding.clone()
        })
    }

    /// Resolve decision at the start of one policy evaluation.
    pub fn decision(&self, endpoint: &Endpoint) -> Result<Export<dyn Decision>, Failure> {
        self.export(endpoint, false, "decision", |loaded| {
            loaded.decision.clone()
        })
    }

    /// Select the current composer and normalize its profile options in one binding step.
    ///
    /// Safe mode always uses the host's factory composer code with empty options.
    pub fn composer(
        &self,
        settings: &ComposerSettings,
        safe_mode: bool,
    ) -> Result<BoundComposer, Failure> {
        let empty = ComposerOptions::new();
        let (name, options) = if safe_mode {
            (&self.composer, &empty)
        } else {
            (&settings.plugin, &settings.options)
        };
        let (selected, loaded) = match self.selected(name, safe_mode) {
            Some(Ok(selected)) => selected,
            Some(Err(causes)) => return Err(unavailable_failure(causes)),
            None => return Err(not_running(name)),
        };
        let (adapter, options) =
            wiring::bind_composer(loaded, options).map_err(|mut failure| {
                let code = described(
                    selected.code.code,
                    self.factory.get(&selected.code.plugin).copied(),
                );
                failure.message = format!("composer {name}, {code}: {}", failure.message);
                failure
            })?;
        Ok(BoundComposer {
            export: Export {
                code: selected.code,
                adapter,
            },
            options,
        })
    }

    /// Absent when nothing runs under the name.
    fn selected(
        &self,
        plugin: &PluginName,
        safe_mode: bool,
    ) -> Option<Result<(&LoadedCode, &Loaded), &[Cause]>> {
        let routes = self.plugins.get(plugin)?;
        // Safe mode replaces only what the host ships; a plugin without factory code keeps its own.
        let selected = if safe_mode {
            routes.factory.as_ref().or(routes.active.as_ref())
        } else {
            routes.active.as_ref()
        }?;
        Some(
            selected
                .loaded
                .as_ref()
                .map(|loaded| (selected, loaded))
                .map_err(Vec::as_slice),
        )
    }

    fn export<T: ?Sized>(
        &self,
        endpoint: &Endpoint,
        safe_mode: bool,
        interface: &str,
        adapter: impl FnOnce(&Loaded) -> Option<Arc<T>>,
    ) -> Result<Export<T>, Failure> {
        if !self.in_effect(endpoint) {
            return Err(self.elsewhere([endpoint]));
        }
        let (selected, loaded) = match self.selected(&endpoint.plugin, safe_mode) {
            Some(Ok(selected)) => selected,
            Some(Err(causes)) => return Err(unavailable_failure(causes)),
            None => return Err(not_running(&endpoint.plugin)),
        };
        let adapter = endpoint.export(loaded, adapter(loaded), interface)?;
        Ok(Export {
            code: selected.code,
            adapter,
        })
    }

    /// The code every running plugin uses, by identity.
    pub(super) fn active_code(&self) -> BTreeMap<PluginId, PluginCode> {
        self.plugins
            .values()
            .filter_map(|routes| routes.active.as_ref())
            .map(|active| (active.code.plugin, active.code.code))
            .collect()
    }

    /// The name of the node this view was built on.
    pub fn node_name(&self) -> &NodeName {
        &self.node_name
    }

    /// Every secret that held a value when this view was built, as it stood on this node; a name
    /// was open here when one of its rows is open.
    ///
    /// Status reads it, so that what it reports missing is what the routes were built without;
    /// routing never asks it.
    pub fn secrets(&self) -> &[ListedSecret] {
        self.open.listed()
    }

    /// The secrets this node had open when this view was built.
    pub(super) fn open(&self) -> &OpenSecrets {
        &self.open
    }

    /// Whether this view was built from `secrets`, the very publication of a secrets store.
    pub(super) fn built_from(&self, secrets: &Arc<OpenSecrets>) -> bool {
        Arc::ptr_eq(&self.open, secrets)
    }

    /// Each secret that a plugin that runs or would run here reads, with the plugin, in plugin
    /// and then secret name order.
    pub fn plugin_secrets(&self) -> impl Iterator<Item = (&PluginName, &SecretName)> {
        self.plugins.iter().flat_map(|(name, routes)| {
            routes
                .active
                .iter()
                .flat_map(move |active| active.secrets.iter().map(move |secret| (name, secret)))
        })
    }

    /// The code that runs under each name in ordinary operation, in name order.
    pub fn active(&self) -> impl Iterator<Item = Active<'_>> {
        self.plugins.iter().filter_map(|(name, routes)| {
            let active = routes.active.as_ref()?;
            Some(Active {
                name,
                code: &active.code,
                source: active.source,
                loaded: active.loaded.as_ref().map_err(Vec::as_slice),
            })
        })
    }
}

fn not_running(plugin: &PluginName) -> Failure {
    Failure {
        code: code::PLUGIN_UNAVAILABLE.into(),
        message: format!("plugin {plugin}: nothing runs"),
        retryable: false,
    }
}

impl State {
    /// Bind one already computed admission result to the identities assigned by the commit, and
    /// to the secrets `open` holds.
    ///
    /// Code that reads a secret `open` lacks cannot serve, on its active route and its factory
    /// route alike, and its causes name each such secret.
    pub fn exports(
        &self,
        admission: Admission,
        open: Arc<OpenSecrets>,
        factory: &[FactoryPlugin],
        composer: &PluginName,
    ) -> Result<Exports, RegistryError> {
        let mut plugins = BTreeMap::new();
        let mut names = self.running_names();
        names.extend(
            factory
                .iter()
                .map(|plugin| (plugin.name.clone(), plugin.id)),
        );
        for (name, plugin) in names {
            let registered = &self.history.registered_name(plugin, &name);
            let active = match self.active(plugin).zip(admission.result(&name)) {
                Some((code, admitted)) => {
                    let source = self.history.source(code)?;
                    Some(self.route(registered, code, source, admitted, &open))
                }
                None => None,
            };
            let factory = self.factory_code(plugin).and_then(|code| {
                let loaded = self.loaded.get(&code)?.clone();
                Some(self.route(registered, code, CodeSource::Factory, Ok(loaded), &open))
            });
            plugins.insert(name.clone(), Routes { active, factory });
        }
        Ok(Exports {
            plugins,
            health: self.node.health.clone(),
            composer: composer.clone(),
            node_name: self.node_name.clone(),
            open,
            factory: self.factory.clone(),
        })
    }

    /// The route to `code` of the plugin registered as `plugin`, which admission judged
    /// `admitted`, given `open`.
    ///
    /// Code that admission accepted and that reads a secret `open` lacks cannot serve, for that
    /// reason alone; code admission rejected keeps admission's causes.
    fn route(
        &self,
        plugin: &PluginName,
        code: CodeRef,
        source: CodeSource,
        admitted: Result<Loaded, Vec<Cause>>,
        open: &OpenSecrets,
    ) -> LoadedCode {
        let secrets = self
            .loaded
            .get(&code)
            .map(|loaded| loaded.secrets.clone())
            .unwrap_or_default();
        let loaded = admitted.and_then(|loaded| {
            let missing = secrets::missing(plugin, &secrets, open);
            if missing.is_empty() {
                Ok(loaded)
            } else {
                Err(missing)
            }
        });
        LoadedCode {
            code,
            source,
            secrets,
            loaded,
        }
    }
}

#[cfg(test)]
impl Exports {
    /// The view of a node named `node_name` on which nothing runs.
    pub(crate) fn of_idle_node(node_name: &str) -> Self {
        Self {
            plugins: BTreeMap::new(),
            health: BTreeMap::new(),
            composer: "composer".parse().unwrap(),
            node_name: node_name.parse().unwrap(),
            open: Arc::default(),
            factory: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::candidate;

    #[test]
    fn an_endpoint_limited_to_other_nodes_resolves_to_no_code_here() {
        let exports = Exports::of_idle_node("mac");
        let elsewhere = candidate("vps-local", Some(&["vps"])).endpoint;
        let failure = exports.embedding(&elsewhere).err().unwrap();
        assert_eq!(failure.code, code::ENDPOINT_ELSEWHERE);
        assert!(!failure.retryable);
    }
}
