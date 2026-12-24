//! The hosts the agent puts beside a build: the one for a build output's Node functions, with their time limits
//! (decision 0023), and for the functions in `api/`, with the file of each (decision 0135); and the one that starts a
//! server in Vercel's zero-config shape (decision 0133), which runs the functions in `api/` beside it when the build has
//! any (decision 0136), and the preload that loads them into a framework's own server (decision 0137). Beside them go
//! what puts the functions beside a server, what runs them (with the Bun beside a host on Node for those a build
//! output gives to Bun, decision 0159), Vercel's helpers for a Node function, how a
//! project's TypeScript is loaded and how each answers for a function, which they import. Each is written
//! within the build through no link: a repository, or the build it ran, can leave `.weft`, or a folder on the way to
//! the project, as a link to anywhere on the server, and nothing is written there.

use std::path::Path;

use std::collections::BTreeMap;

use weft_adapter_config_vercel::{FUNCTION_HOST, FUNCTION_LIMITS};
use weft_adapter_frameworks::{
    ANSWERING, ANSWERING_SCRIPT, BESIDE, BESIDE_SCRIPT, FUNCTIONS_PRELOAD, FUNCTIONS_PRELOAD_SCRIPT,
    SERVER_HOST, SERVER_HOST_SCRIPT, TYPESCRIPT_HOOKS, TYPESCRIPT_HOOKS_SCRIPT,
};
use weft_domain::{API_MANIFEST, DeploySpec};
use weft_folders::Folder;

const FUNCTION_HOST_SCRIPT: &str = include_str!("function-host.mjs");
/// What runs the functions, which the function host serves and the server host loads beside its server.
const FUNCTIONS: &str = ".weft/functions.mjs";
const FUNCTIONS_SCRIPT: &str = include_str!("functions.mjs");
/// Where Vercel's helpers for a Node function go, beside the function host that imports them.
const NODE_HELPERS: &str = ".weft/node-helpers.mjs";
const NODE_HELPERS_SCRIPT: &str = include_str!("node-helpers.mjs");
/// What the bodies of requests to functions may hold of the process's memory (decision 0233).
const REQUEST_BODIES: &str = ".weft/request-bodies.mjs";
const REQUEST_BODIES_SCRIPT: &str = include_str!("request-bodies.mjs");
/// Bytes a request to a function may carry, by name, for each whose project says so (`maxBodySize`).
const BODY_LIMITS: &str = ".weft/function-body-limits.json";
/// The functions that stop as soon as their visitor leaves (decision 0023), by name.
const FUNCTION_CANCELS: &str = ".weft/function-cancels.json";
/// The Bun beside a host on Node, for the functions a build output gives to Bun (decision 0159).
const ON_BUN: &str = ".weft/on-bun.mjs";
const ON_BUN_SCRIPT: &str = include_str!("on-bun.mjs");

/// Writes each host the build needs into its project's folder, in `workdir`, the agent's own.
pub(crate) fn write(spec: &DeploySpec, workdir: &Path) -> Result<(), String> {
    let output = spec.output.as_ref().filter(|output| !output.functions.is_empty());
    let api = spec.api_functions().filter(|api| !api.functions.is_empty());
    let server = spec.services.iter().any(|service| service.command.contains(SERVER_HOST));
    if output.is_none() && api.is_none() && !server {
        return Ok(());
    }
    // The agent's own folder may be reached through a link of the operator's; nothing in the build may.
    let base = std::fs::canonicalize(workdir)
        .and_then(|base| Folder::open(&base))
        .map_err(|e| format!("built, but could not find its folder: {e}"))?;
    let root = spec.root().ok().flatten().map(|root| format!("{}/", root.as_str())).unwrap_or_default();
    let put = |path: &str, bytes: &[u8]| base.write(&format!("{root}{path}"), bytes, None);
    put(TYPESCRIPT_HOOKS, TYPESCRIPT_HOOKS_SCRIPT.as_bytes())
        .and_then(|()| put(ANSWERING, ANSWERING_SCRIPT.as_bytes()))
        .map_err(|e| format!("built, but could not write the scripts the hosts share: {e}"))?;
    // What the project says of each function: its time limit, whether it stops with its visitor, and what it may be sent.
    let said = output.map(|output| (&output.time_limits, &output.cancels, &output.body_limits));
    let said = said.or_else(|| api.map(|api| (&api.time_limits, &api.cancels, &api.body_limits)));
    if let Some((limits, cancels, bodies)) = said {
        let limits = serde_json::to_vec(limits).unwrap_or_default();
        let cancels = serde_json::to_vec(cancels).unwrap_or_default();
        let bodies = serde_json::to_vec(bodies).unwrap_or_default();
        put(FUNCTIONS, FUNCTIONS_SCRIPT.as_bytes())
            .and_then(|()| put(NODE_HELPERS, NODE_HELPERS_SCRIPT.as_bytes()))
            .and_then(|()| put(ON_BUN, ON_BUN_SCRIPT.as_bytes()))
            .and_then(|()| put(FUNCTION_LIMITS, &limits))
            .and_then(|()| put(FUNCTION_CANCELS, &cancels))
            .and_then(|()| put(REQUEST_BODIES, REQUEST_BODIES_SCRIPT.as_bytes()))
            .and_then(|()| put(BODY_LIMITS, &bodies))
            .map_err(|e| format!("built, but could not write the function host: {e}"))?;
    }
    // Beside a server, the server host runs them in its own process, with no host of their own.
    if output.is_some() || spec.api.is_some() {
        put(FUNCTION_HOST, FUNCTION_HOST_SCRIPT.as_bytes())
            .map_err(|e| format!("built, but could not write the function host: {e}"))?;
    }
    if let Some(api) = api {
        let files: BTreeMap<&str, &str> =
            api.functions.iter().map(|function| (function.name.as_str(), function.file.as_str())).collect();
        put(API_MANIFEST, &serde_json::to_vec(&files).unwrap_or_default())
            .map_err(|e| format!("built, but could not write the function host: {e}"))?;
    }
    if server {
        put(SERVER_HOST, SERVER_HOST_SCRIPT.as_bytes())
            .and_then(|()| put(BESIDE, BESIDE_SCRIPT.as_bytes()))
            .map_err(|e| format!("built, but could not write the server host: {e}"))?;
    }
    // Beside a framework's own server, the preload its web process is started with (decision 0137).
    if api.is_some() && spec.preloads_functions() {
        put(FUNCTIONS_PRELOAD, FUNCTIONS_PRELOAD_SCRIPT.as_bytes())
            .and_then(|()| put(BESIDE, BESIDE_SCRIPT.as_bytes()))
            .map_err(|e| format!("built, but could not write the functions' preload: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "hosts_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "hosts_running_tests.rs"]
mod running_tests;

#[cfg(test)]
#[path = "hosts_body_tests.rs"]
mod body_tests;

#[cfg(test)]
#[path = "hosts_bun_tests.rs"]
mod bun_tests;

#[cfg(test)]
#[path = "hosts_visitor_tests.rs"]
mod visitor_tests;

#[cfg(test)]
#[path = "hosts_port_tests.rs"]
mod port_tests;
