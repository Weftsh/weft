//! The parts of `package.json` detection reads.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};
use weft_ports::ConfigError;

pub(crate) const FILE: &str = "package.json";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Package {
    scripts: BTreeSet<String>,
    /// `dependencies` and `devDependencies` together, each with the version it asks for (empty where that is not a
    /// string).
    dependencies: BTreeMap<String, String>,
    /// Corepack's `packageManager`.
    pub(crate) manager: Option<String>,
    /// `engines.node`: the Node it asks for (decision 0090).
    pub(crate) node: Option<String>,
    /// `engines.bun`: the Bun it runs on (decision 0134).
    pub(crate) bun: Option<String>,
}

impl Package {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, ConfigError> {
        let value: Value = serde_json::from_slice(bytes).map_err(|e| invalid(&e.to_string()))?;
        let Value::Object(object) = value else { return Err(invalid("is not a JSON object")) };
        let keys = |field: &str| -> Result<Vec<String>, ConfigError> {
            match object.get(field) {
                None | Some(Value::Null) => Ok(Vec::new()),
                Some(Value::Object(map)) => Ok(map.keys().cloned().collect()),
                Some(_) => Err(invalid(&format!("`{field}` is not an object"))),
            }
        };
        let versions = |field: &str| -> Result<BTreeMap<String, String>, ConfigError> {
            match object.get(field) {
                None | Some(Value::Null) => Ok(BTreeMap::new()),
                Some(Value::Object(map)) => Ok(map
                    .iter()
                    // ast-grep-ignore: json-as-unwrap-or — package.json dependency values may be objects; empty means "any"
                    .map(|(name, version)| (name.clone(), version.as_str().unwrap_or_default().to_owned()))
                    .collect()),
                Some(_) => Err(invalid(&format!("`{field}` is not an object"))),
            }
        };
        let mut dependencies = versions("devDependencies")?;
        dependencies.extend(versions("dependencies")?);
        Ok(Self {
            scripts: keys("scripts")?.into_iter().collect(),
            dependencies,
            manager: string(&object, "packageManager")?,
            node: engine(&object, "node"),
            bun: engine(&object, "bun"),
        })
    }

    pub(crate) fn has_script(&self, name: &str) -> bool {
        self.scripts.contains(name)
    }

    pub(crate) fn depends_on(&self, name: &str) -> bool {
        self.dependencies.contains_key(name)
    }

    /// The version a dependency asks for.
    pub(crate) fn version(&self, name: &str) -> Option<&str> {
        self.dependencies.get(name).map(String::as_str)
    }

    /// Whether any dependency's name starts with `prefix` (`@sveltejs/adapter-`).
    pub(crate) fn depends_on_any(&self, prefix: &str) -> bool {
        self.dependencies.keys().any(|name| name.starts_with(prefix))
    }
}

/// What `engines` says of `name`, where it says it in words.
fn engine(object: &Map<String, Value>, name: &str) -> Option<String> {
    object.get("engines").and_then(|engines| engines.get(name)).and_then(Value::as_str).map(str::to_owned)
}

fn string(object: &Map<String, Value>, field: &str) -> Result<Option<String>, ConfigError> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(invalid(&format!("`{field}` is not a string"))),
    }
}

fn invalid(message: &str) -> ConfigError {
    ConfigError::Invalid { file: FILE.to_owned(), message: message.to_owned() }
}
