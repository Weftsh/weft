//! The hosts the agent puts beside a build: the one for a build output's Node functions, with their time limits
//! (decision 0023), and the one that starts a server in Vercel's zero-config shape (decision 0133). Each is written
//! within the build through no link: a repository, or the build it ran, can leave `.weft`, or a folder on the way to
//! the project, as a link to anywhere on the server, and nothing is written there.

use std::path::Path;
use std::time::SystemTime;

use weft_adapter_config_vercel::{FUNCTION_HOST, FUNCTION_LIMITS};
use weft_adapter_frameworks::{SERVER_HOST, SERVER_HOST_SCRIPT};
use weft_domain::DeploySpec;

use crate::caches_files::{millis, write_within};

const FUNCTION_HOST_SCRIPT: &str = include_str!("function-host.mjs");

/// Writes each host the build needs into its project's folder, in `workdir`, the agent's own.
pub(crate) fn write(spec: &DeploySpec, workdir: &Path) -> Result<(), String> {
    let functions = spec.output.as_ref().filter(|output| !output.functions.is_empty());
    let server = spec.services.iter().any(|service| service.command.contains(SERVER_HOST));
    if functions.is_none() && !server {
        return Ok(());
    }
    // The agent's own folder may be reached through a link of the operator's; nothing in the build may.
    let base =
        std::fs::canonicalize(workdir).map_err(|e| format!("built, but could not find its folder: {e}"))?;
    let root = spec.root().ok().flatten().map(|root| format!("{}/", root.as_str())).unwrap_or_default();
    let now = millis(Some(SystemTime::now()));
    let put = |path: &str, bytes: &[u8]| write_within(&base, &format!("{root}{path}"), bytes, now);
    if let Some(output) = functions {
        let limits = serde_json::to_vec(&output.time_limits).unwrap_or_default();
        put(FUNCTION_HOST, FUNCTION_HOST_SCRIPT.as_bytes())
            .and_then(|()| put(FUNCTION_LIMITS, &limits))
            .map_err(|e| format!("built, but could not write the function host: {e}"))?;
    }
    if server {
        put(SERVER_HOST, SERVER_HOST_SCRIPT.as_bytes())
            .map_err(|e| format!("built, but could not write the server host: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "hosts_tests.rs"]
mod tests;
