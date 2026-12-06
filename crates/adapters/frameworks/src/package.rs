//! The parts of `package.json` detection reads.

use std::collections::BTreeSet;

use serde_json::{Map, Value};
use weft_ports::ConfigError;

pub(crate) const FILE: &str = "package.json";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Package {
    scripts: BTreeSet<String>,
    /// `dependencies` and `devDependencies` together.
    dependencies: BTreeSet<String>,
    /// Corepack's `packageManager`.
    pub(crate) manager: Option<String>,
    /// `engines.node`: the Node it asks for (decision 0090).
    pub(crate) node: Option<String>,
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
        let mut dependencies: BTreeSet<String> = keys("dependencies")?.into_iter().collect();
        dependencies.extend(keys("devDependencies")?);
        Ok(Self {
            scripts: keys("scripts")?.into_iter().collect(),
            dependencies,
            manager: string(&object, "packageManager")?,
            node: object
                .get("engines")
                .and_then(|engines| engines.get("node"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    }

    pub(crate) fn has_script(&self, name: &str) -> bool {
        self.scripts.contains(name)
    }

    pub(crate) fn depends_on(&self, name: &str) -> bool {
        self.dependencies.contains(name)
    }

    /// Whether any dependency's name starts with `prefix` (`@sveltejs/adapter-`).
    pub(crate) fn depends_on_any(&self, prefix: &str) -> bool {
        self.dependencies.iter().any(|name| name.starts_with(prefix))
    }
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
