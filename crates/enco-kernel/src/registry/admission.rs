use super::*;

/// The plugin under each name: what runs on this node, or what would.
pub(super) type Composition = BTreeMap<PluginName, Composed>;

/// One plugin of a composition.
#[derive(Clone)]
pub(super) struct Composed {
    /// The code it runs.
    pub code: CodeRef,
    /// Its [registered name](History::registered_name), by which causes name it.
    pub registered_name: PluginName,
}

/// Whether the code under each name of a composition can run on this node, and why not.
///
/// It depends only on the code's own facts, never on its users, nor on the secrets this node
/// can open: those come and go without a registration, so the view alone reads them.
#[derive(Default)]
pub(super) struct Admission(BTreeMap<PluginName, Result<Loaded, Vec<Cause>>>);

pub(super) fn users(uses: &[Use], name: &PluginName) -> Vec<String> {
    uses.iter()
        .filter(|usage| usage.plugin() == name)
        .map(|usage| usage.user.clone())
        .collect()
}

/// Evaluate one complete composition, independent of how it was assembled.
///
/// `loaded` looks up the code it names. Of plugins that export the same tool none can run, and
/// each has the same cause.
pub(super) fn evaluate<'a>(
    composition: &Composition,
    loaded: impl Fn(&CodeRef) -> Option<&'a Loaded>,
    host_tool_names: &[String],
) -> Admission {
    let mut causes: BTreeMap<PluginName, Vec<Cause>> = BTreeMap::new();
    // Each tool with the plugins that export it: by the name here, and by the registered one.
    let mut exporters: BTreeMap<&str, Vec<(&PluginName, &PluginName)>> = BTreeMap::new();
    for (name, plugin) in composition {
        let registered = &plugin.registered_name;
        let causes = causes.entry(name.clone()).or_default();
        let Some(loaded) = loaded(&plugin.code) else {
            causes.push(Cause::NotLoaded {
                plugin: registered.clone(),
            });
            continue;
        };
        if let Some(tools) = &loaded.tools {
            for spec in &tools.specs {
                if host_tool_names.contains(&spec.name) {
                    causes.push(Cause::ToolReserved {
                        plugin: registered.clone(),
                        tool: spec.name.clone(),
                    });
                } else {
                    let exporters = exporters.entry(&spec.name).or_default();
                    exporters.push((name, registered));
                }
            }
        }
    }
    for (tool, exporters) in exporters {
        if exporters.len() < 2 {
            continue;
        }
        let plugins = exporters.iter().map(|(_, plugin)| *plugin);
        let mut plugins: Vec<_> = plugins.cloned().collect();
        plugins.sort();
        let conflict = Cause::ToolConflict {
            tool: tool.into(),
            plugins,
        };
        for (name, _) in exporters {
            let causes = causes.entry(name.clone()).or_default();
            causes.push(conflict.clone());
        }
    }
    let admitted = composition.iter().map(|(name, plugin)| {
        let causes = causes.remove(name).unwrap_or_default();
        let result = match loaded(&plugin.code) {
            Some(loaded) if causes.is_empty() => Ok(loaded.clone()),
            _ => Err(causes),
        };
        (name.clone(), result)
    });
    Admission(admitted.collect())
}

impl Admission {
    pub fn result(&self, name: &PluginName) -> Option<Result<Loaded, Vec<Cause>>> {
        self.0.get(name).cloned()
    }

    /// Absent for names not running.
    pub fn get(&self, name: &PluginName) -> Option<Result<&Loaded, &[Cause]>> {
        self.0
            .get(name)
            .map(|result| result.as_ref().map_err(Vec::as_slice))
    }

    /// Decide whether an intentional change from `before` to this admission may be accepted.
    ///
    /// An intentional change must leave its candidates and every new or changed use working,
    /// and must not stop anything that worked before. Failures that predate the change and that
    /// it does not touch stay reported without blocking it, so repairs can land one at a time.
    pub fn accept_change(
        &self,
        before: &Self,
        candidates: &[PluginName],
        uses: &[Use],
        previous: &[Use],
    ) -> Result<(), Vec<Cause>> {
        for (name, result) in &self.0 {
            if let Err(causes) = result
                && (candidates.contains(name) || matches!(before.get(name), Some(Ok(_))))
            {
                return Err(causes.clone());
            }
        }
        for usage in uses {
            let changed = !previous
                .iter()
                .any(|old| old.user == usage.user && old.same_call(usage));
            if let Err(cause) = usage.served_by(self.get(usage.plugin()))
                && (changed || usage.served_by(before.get(usage.plugin())).is_ok())
            {
                return Err(vec![cause]);
            }
        }
        Ok(())
    }
}
