//! The architecture check: every crate's declared dependencies against architecture.json.
//!
//! Cargo already refuses an undeclared dependency, so checking the declarations is checking the code.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::Result;
use crate::metadata::{DepKind, Package, field};

/// What one layer may depend on.
#[derive(Debug)]
struct Layer {
    /// Text that may not appear in the layer's non-test code (`std::fs`, `Instant::now`, ...).
    forbidden_code: Vec<String>,
    may_use: Vec<String>,
    dev_may_use: Vec<String>,
    external: Allow,
    dev_external: Allow,
}

#[derive(Debug)]
enum Allow {
    Any,
    Only(Vec<String>),
}

impl Allow {
    fn permits(&self, name: &str) -> bool {
        match self {
            Self::Any => true,
            Self::Only(names) => names.iter().any(|allowed| allowed == name),
        }
    }
}

/// A crate closed to all but the crates it names.
#[derive(Debug)]
struct Closed {
    importable_by: Vec<String>,
    reason: String,
}

#[derive(Debug)]
pub(crate) struct Architecture {
    layers: BTreeMap<String, Layer>,
    vendors: Vec<String>,
    crates: BTreeMap<String, String>,
    /// Crates only some crates may depend on, with the reason.
    closed: BTreeMap<String, Closed>,
}

impl Architecture {
    pub(crate) fn load(root: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(root.join("architecture.json"))?;
        Self::from_json(&serde_json::from_str(&text)?)
    }

    pub(crate) fn from_json(json: &Value) -> Result<Self> {
        let layers = field(json, "layers")
            .as_object()
            .ok_or("architecture.json: `layers` must be an object")?
            .iter()
            .map(|(name, layer)| Ok((name.clone(), parse_layer(name, layer)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        let entries =
            field(json, "crates").as_object().ok_or("architecture.json: `crates` must be an object")?;
        let mut crates = BTreeMap::new();
        let mut closed = BTreeMap::new();
        for (name, entry) in entries {
            // A crate is `"name": "layer"`, or `"name": {"layer": ..., "importableBy": [...], "reason": ...}`.
            let layer = entry
                .as_str()
                .or_else(|| field(entry, "layer").as_str())
                .ok_or_else(|| format!("architecture.json: {name} needs a layer"))?;
            crates.insert(name.clone(), layer.to_owned());
            if entry.is_object() {
                let reason =
                    // ast-grep-ignore: json-as-unwrap-or — architecture.json closed-crate reason is optional prose
                    field(entry, "reason").as_str().unwrap_or("closed in architecture.json").to_owned();
                closed.insert(
                    name.clone(),
                    Closed { importable_by: strings(field(entry, "importableBy")), reason },
                );
            }
        }
        Ok(Self { layers, vendors: strings(field(json, "vendors")), crates, closed })
    }

    /// Each crate's directory with the code its layer forbids: (crate dir, forbidden texts).
    pub(crate) fn forbidden_code<'a>(&'a self, packages: &'a [Package]) -> Vec<(&'a str, &'a [String])> {
        packages
            .iter()
            .filter_map(|p| {
                let layer = self.layers.get(self.layer_of(&p.name)?)?;
                (!layer.forbidden_code.is_empty())
                    .then_some((p.dir.as_str(), layer.forbidden_code.as_slice()))
            })
            .collect()
    }

    pub(crate) fn layer_of(&self, crate_name: &str) -> Option<&str> {
        self.crates.get(crate_name).map(String::as_str)
    }

    /// Every broken rule, each with what to do about it. Empty means the workspace keeps its shape.
    pub(crate) fn violations(&self, packages: &[Package]) -> Vec<String> {
        let mut found = Vec::new();
        for (name, layer) in &self.crates {
            if !self.layers.contains_key(layer) {
                found.push(format!("{name} is in layer `{layer}`, which architecture.json does not declare"));
            }
            if !packages.iter().any(|package| &package.name == name) {
                found.push(format!("architecture.json lists {name}, which is not a workspace member"));
            }
        }
        for package in packages {
            match self.crates.get(&package.name).and_then(|layer| self.layers.get(layer).map(|l| (layer, l)))
            {
                Some((layer_name, layer)) => self.check_package(package, layer_name, layer, &mut found),
                None => found.push(format!(
                    "{} is not in architecture.json: give it a layer in `crates` before adding code to it",
                    package.name
                )),
            }
        }
        found
    }

    fn check_package(&self, package: &Package, layer_name: &str, layer: &Layer, found: &mut Vec<String>) {
        for dep in package.dependencies.iter().filter(|d| d.is_path) {
            if let Some(closed) = self.closed.get(&dep.name)
                && !closed.importable_by.contains(&package.name)
            {
                found.push(format!(
                    "{} may not depend on {}: only {} may ({})",
                    package.name,
                    dep.name,
                    list(&closed.importable_by),
                    closed.reason
                ));
            }
        }
        for dep in &package.dependencies {
            let dev = dep.kind == DepKind::Dev;
            if dep.is_path {
                if let Some(problem) = self.check_internal(package, &dep.name, dev, layer_name, layer) {
                    found.push(problem);
                }
            } else if self.vendors.iter().any(|vendor| vendor == &dep.name) && layer_name != "adapter" {
                found.push(format!(
                    "{} uses the vendor crate {}: vendor SDKs live only in adapters, behind a port",
                    package.name, dep.name
                ));
            } else if !(layer.external.permits(&dep.name) || (dev && layer.dev_external.permits(&dep.name))) {
                found.push(format!(
                    "{} ({layer_name}) may not depend on the external crate {}. Keep I/O and heavy crates in adapters, or add it to the layer's allow list in architecture.json with a reason in the commit",
                    package.name, dep.name
                ));
            }
        }
    }

    fn check_internal(
        &self,
        package: &Package,
        dep: &str,
        dev: bool,
        layer_name: &str,
        layer: &Layer,
    ) -> Option<String> {
        let target = self.layer_of(dep)?;
        if target == "ee" && layer_name != "ee" {
            return Some(format!(
                "{} depends on {dep}: nothing public may depend on ee/. Wire hosted-only code in at a hosted composition root",
                package.name
            ));
        }
        let mut allowed = layer.may_use.clone();
        if dev {
            allowed.extend(layer.dev_may_use.iter().cloned());
        }
        if allowed.iter().any(|l| l == target) {
            return None;
        }
        Some(format!(
            "{} ({layer_name}) may not depend on {dep} ({target}). Allowed: {}. Move the code, or change architecture.json deliberately in the same commit",
            package.name,
            list(&allowed)
        ))
    }
}

fn parse_layer(name: &str, layer: &Value) -> Result<Layer> {
    if !layer.is_object() {
        return Err(format!("architecture.json: layer `{name}` must be an object").into());
    }
    Ok(Layer {
        forbidden_code: strings(field(layer, "forbiddenCode")),
        may_use: strings(field(layer, "mayUse")),
        dev_may_use: strings(field(layer, "devMayUse")),
        external: allow(field(layer, "external")),
        dev_external: allow(field(layer, "devExternal")),
    })
}

fn allow(value: &Value) -> Allow {
    if value.as_str() == Some("*") { Allow::Any } else { Allow::Only(strings(value)) }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn list(items: &[String]) -> String {
    if items.is_empty() { "nothing".to_owned() } else { items.join(", ") }
}

#[cfg(test)]
#[path = "architecture_tests.rs"]
mod tests;
