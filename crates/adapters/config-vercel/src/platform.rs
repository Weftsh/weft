//! platform.json, Weft's own deploy file (decision 0061): vercel.json's keys that Weft applies, said the same way
//! and read by the same code, crons that run a command (decision 0095), how much a request to a function may carry
//! (`maxBodySize`), and a Procfile's processes as `processes`. Every document is checked against the published schema
//! first, so a key Weft does not know stops the deploy rather than being ignored.

use serde_json::Value;
use weft_domain::{ConfigKind, DeploySpec};
use weft_ports::{ConfigError, ConfigSource, RepoFiles};

use crate::json::FILE as VERCEL_FILE;

pub(crate) const FILE: &str = "platform.json";

/// The schema editors complete from (`$schema`), weft.sh serves and every document is checked against.
pub(crate) const SCHEMA: &str = include_str!("../../../../skills/weft/platform.schema.json");

/// The `platform.json` adapter.
#[derive(Debug, Clone, Copy, Default)]
pub struct PlatformJson;

impl ConfigSource for PlatformJson {
    fn kind(&self) -> ConfigKind {
        ConfigKind::Platform
    }

    fn load(&self, files: &dyn RepoFiles) -> Result<Option<DeploySpec>, ConfigError> {
        let Some(bytes) = files.read(FILE) else { return Ok(None) };
        let document: Value =
            serde_json::from_slice(&bytes).map_err(|error| invalid(format!("is not valid JSON: {error}")))?;
        let schema: Value = serde_json::from_str(SCHEMA)
            .map_err(|error| invalid(format!("cannot be checked: Weft's own schema is broken ({error})")))?;
        crate::schema::check(&schema, &document).map_err(invalid)?;
        let keys =
            document.as_object().ok_or_else(|| invalid("`(top level)` must be an object".to_owned()))?;
        let mut spec = DeploySpec::empty(ConfigKind::Platform);
        for (key, value) in keys {
            match key.as_str() {
                "processes" => processes(&mut spec, value)?,
                "crons" => spec.crons.extend(crate::settings::crons(value, true).map_err(ours)?),
                "functions" => crate::settings::functions(&mut spec, value, true).map_err(ours)?,
                _ => crate::apply(&mut spec, key, value).map_err(ours)?,
            }
        }
        warn_of_secrets(&mut spec, "env", keys.get("env"));
        warn_of_secrets(&mut spec, "build.env", keys.get("build").and_then(|build| build.get("env")));
        // The reader it shares with vercel.json names that file in what it says; here it read this one.
        for warning in &mut spec.warnings {
            if warning.file == VERCEL_FILE {
                FILE.clone_into(&mut warning.file);
            }
        }
        Ok(Some(spec))
    }
}

/// `processes`, by the Procfile's rules (the domain's `add_process`).
fn processes(spec: &mut DeploySpec, value: &Value) -> Result<(), ConfigError> {
    for (name, command) in value.as_object().into_iter().flatten() {
        let command =
            command.as_str().ok_or_else(|| invalid(format!("`processes.{name}` must be a string")))?;
        spec.add_process(name, command).map_err(|error| invalid(format!("`processes.{name}` {error}")))?;
    }
    Ok(())
}

/// A warning for each variable whose name says it is a secret: the file is committed in plain text. Names a
/// framework makes public on purpose (`NEXT_PUBLIC_`, `VITE_`, `PUBLIC_`) are left alone.
fn warn_of_secrets(spec: &mut DeploySpec, at: &str, variables: Option<&Value>) {
    for name in variables.and_then(Value::as_object).into_iter().flat_map(|variables| variables.keys()) {
        if looks_secret(name) {
            let message = "is committed in plain text, and its name says it is a secret: set it with `weft env set` \
                           instead, and replace it if it was real";
            spec.warn(FILE, &format!("{at}.{name}"), message);
        }
    }
}

fn looks_secret(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    if ["NEXT_PUBLIC_", "VITE_", "PUBLIC_"].iter().any(|public| name.starts_with(public)) {
        return false;
    }
    ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "PRIVATE", "CREDENTIAL"].iter().any(|word| name.contains(word))
        || name.ends_with("_KEY")
        || name == "KEY"
}

fn invalid(message: String) -> ConfigError {
    ConfigError::Invalid { file: FILE.to_owned(), message }
}

/// An error from the reader shared with vercel.json, which names that file: here it read this one.
fn ours(error: ConfigError) -> ConfigError {
    match error {
        ConfigError::Invalid { message, .. } => invalid(message),
    }
}

#[cfg(test)]
#[path = "platform_tests.rs"]
mod tests;
