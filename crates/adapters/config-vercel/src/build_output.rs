//! `ConfigSource` for Vercel's Build Output API v3 (decision 0023): what a build left in `.vercel/output`,
//! which framework adapters (SvelteKit's, Astro's, Nuxt's Vercel targets) write. Its static files are served
//! from `static/`, its routes from `config.json`, and its Node functions by a host the agent writes beside
//! them; edge functions run there too, as web-standard handlers, until workerd runs them (decision 0027).
//! A route's `middlewarePath` has the router call that function before it goes on (the build's middleware).
//! A function with a `.prerender-config.json` has its answers kept by the router (`prerender`, decision 0148).
//! A route's `transforms` change the request and the response as it matches (`transforms`, decision 0149), and its
//! `has` and `missing` say what a request must hold, or must not, for it to match (`conditions`, decision 0150).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};
use weft_domain::{
    BuildOutput, ConfigKind, DeploySpec, FileOverride, OutputRoute, RouteEntry, Service, ServiceKind,
};
use weft_ports::{ConfigError, ConfigSource, Met, PastLimit, RepoFiles, WalkLimits, walk_repo};

use crate::settings;

const DIR: &str = ".vercel/output";
pub(crate) const FILE: &str = ".vercel/output/config.json";

/// Where the agent writes the function host, and how it is started.
pub use weft_domain::FUNCTION_HOST;
/// Where the agent writes each function's time limit, beside the host, which reads it as it starts.
pub const FUNCTION_LIMITS: &str = ".weft/function-limits.json";
const HOST_COMMAND: &str = weft_domain::OUTPUT_HOST_COMMAND;

#[derive(Debug, Clone, Copy, Default)]
pub struct BuildOutputApi;

fn invalid(message: impl Into<String>) -> ConfigError {
    ConfigError::Invalid { file: FILE.to_owned(), message: message.into() }
}

fn text(entry: &Map<String, Value>, key: &str) -> Option<String> {
    entry.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// The route at `at`, or `None` when it is left out (a condition Weft cannot read, decision 0150).
fn route(spec: &mut DeploySpec, at: &str, value: &Value) -> Result<Option<OutputRoute>, ConfigError> {
    let entry = value.as_object().ok_or_else(|| invalid(format!("{at} is not an object")))?;
    if let Some(handle) = text(entry, "handle") {
        return Ok(Some(OutputRoute::Phase(handle)));
    }
    let src = text(entry, "src").ok_or_else(|| invalid(format!("{at} has no src")))?;
    let headers = match entry.get("headers") {
        Some(Value::Object(headers)) => headers
            .iter()
            .filter_map(|(name, value)| value.as_str().map(|v| (name.clone(), v.to_owned())))
            .collect(),
        _ => Vec::new(),
    };
    let methods = match entry.get("methods") {
        Some(Value::Array(methods)) => {
            methods.iter().filter_map(Value::as_str).map(str::to_ascii_uppercase).collect()
        }
        _ => Vec::new(),
    };
    // `check` is how every later phase runs here: the filesystem is looked at after each destination.
    // `middlewareRawSrc` (the matchers as written) and `override` (a hint for merging route lists) change
    // nothing the router does.
    const READ: [&str; 14] = [
        "env",
        "has",
        "missing",
        "src",
        "dest",
        "headers",
        "status",
        "methods",
        "continue",
        "check",
        "middlewarePath",
        "middlewareRawSrc",
        "override",
        "transforms",
    ];
    for key in entry.keys() {
        if !READ.contains(&key.as_str()) {
            spec.warn(FILE, &format!("{at}.{key}"), "not applied yet: the route is followed without it");
        }
    }
    let middleware = text(entry, "middlewarePath").map(|path| path.trim_start_matches('/').to_owned());
    let mut conditions = |key: &str| {
        let Some(value) = entry.get(key) else { return Some(Vec::new()) };
        let (read, unread) = crate::conditions::conditions(value);
        let then =
            if middleware.is_some() { "the middleware runs without it" } else { "the route is left out" };
        for (which, why) in &unread {
            spec.warn(FILE, &format!("{at}.{key}{which}"), &format!("{why}: {then}"));
        }
        (unread.is_empty() || middleware.is_some()).then_some(read)
    };
    let (Some(has), Some(missing)) = (conditions("has"), conditions("missing")) else { return Ok(None) };
    let env = crate::route_env::names(entry.get("env")).unwrap_or_else(|why| {
        spec.warn(FILE, &format!("{at}.env"), &format!("{why}: the route fills no variables"));
        Vec::new()
    });
    let env = crate::route_env::said(spec, FILE, at, env);
    Ok(Some(OutputRoute::Route(RouteEntry {
        env,
        src,
        dest: text(entry, "dest"),
        headers,
        status: entry.get("status").and_then(Value::as_u64).and_then(|s| u16::try_from(s).ok()),
        methods,
        // ast-grep-ignore: json-as-unwrap-or — Build Output route continue defaults false when omitted or wrong
        continue_after: entry.get("continue").and_then(Value::as_bool).unwrap_or(false),
        middleware,
        transforms: entry
            .get("transforms")
            .map(|t| crate::transforms::transforms(spec, at, t))
            .unwrap_or_default(),
        has,
        missing,
    })))
}

/// `overrides`: files served at another path, or with another content type.
fn overrides(value: &Value) -> Result<Vec<FileOverride>, ConfigError> {
    let map = value.as_object().ok_or_else(|| invalid("overrides is not an object"))?;
    let read = |file: &String, entry: &Value| FileOverride {
        file: file.trim_start_matches('/').to_owned(),
        path: entry.get("path").and_then(Value::as_str).map(|p| p.trim_start_matches('/').to_owned()),
        content_type: entry.get("contentType").and_then(Value::as_str).map(str::to_owned),
    };
    Ok(map.iter().map(|(file, entry)| read(file, entry)).collect())
}

/// What `functions/` holds: each function by path, as `<path>.func` names it, the time limits their own
/// `.vc-config.json` files set (`maxDuration`, in seconds), and those that stop as their visitor leaves
/// (`supportsCancellation`).
#[derive(Default)]
struct Found {
    names: Vec<String>,
    limits: BTreeMap<String, u64>,
    cancels: BTreeSet<String>,
    prerenders: BTreeMap<String, weft_domain::Prerender>,
    /// Those its `.vc-config.json` gives to Bun (decision 0159).
    bun: Vec<String>,
    /// Whether any is given to Node, which keeps the host on Node, with a Bun beside it for Bun's.
    node: bool,
}

/// What a deploy reads of `functions/`: a page rendered ahead leaves four names there, so far more than any site's.
const LIMITS: WalkLimits = WalkLimits { files: 200_000, deep: 32 };

/// The functions in `functions/`; edge functions are warned about.
fn functions(spec: &mut DeploySpec, files: &dyn RepoFiles) -> Result<Found, ConfigError> {
    // A function's own files are its own: `<path>.func` is taken as one, a folder or a link to another's.
    let met = |name: &str| if name.ends_with(".func") { Met::Take } else { Met::LookIn };
    let dir = format!("{DIR}/functions");
    let paths = walk_repo(files, &dir, LIMITS, met).map_err(|past| {
        invalid(match past {
            PastLimit::Files => {
                format!("functions/ holds more than {} files, more than a deploy reads", LIMITS.files)
            }
            PastLimit::Deep => format!(
                "functions/ goes more than {} folders deep: a link in it may lead back to a folder above it",
                LIMITS.deep
            ),
        })
    })?;
    let mut found = Found::default();
    for function in paths.iter().filter_map(|path| path.strip_suffix(".func")) {
        let config = files.read(&format!("{dir}/{function}.func/.vc-config.json"));
        let config: Value =
            config.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or(Value::Null);
        if let Some(seconds) = config.get("maxDuration").and_then(Value::as_u64).filter(|s| *s > 0) {
            found.limits.insert(function.to_owned(), seconds);
        }
        if config.get("supportsCancellation").and_then(Value::as_bool) == Some(true) {
            found.cancels.insert(function.to_owned());
        }
        // ast-grep-ignore: json-as-unwrap-or — .vc-config.json runtime defaults empty (Node) when omitted or wrong
        let runtime = config.get("runtime").and_then(Value::as_str).unwrap_or_default();
        if runtime.starts_with("edge") {
            let at = format!("functions/{function}.func");
            let note =
                "an edge function: run by Node, which has the web APIs edge code uses, until workerd runs it";
            spec.warn(FILE, &at, note);
        }
        if runtime.starts_with("bun") {
            found.bun.push(function.to_owned());
        } else if !runtime.starts_with("edge") {
            found.node = true;
        }
        if let Some(prerender) = crate::prerender::read(spec, files, &dir, function) {
            found.prerenders.insert(function.to_owned(), prerender);
        }
        found.names.push(function.to_owned());
    }
    Ok(found)
}

impl ConfigSource for BuildOutputApi {
    fn kind(&self) -> ConfigKind {
        ConfigKind::BuildOutput
    }

    fn load(&self, files: &dyn RepoFiles) -> Result<Option<DeploySpec>, ConfigError> {
        let Some(bytes) = files.read(FILE) else { return Ok(None) };
        let config: Value = serde_json::from_slice(&bytes).map_err(|e| invalid(format!("not JSON: {e}")))?;
        let config = config.as_object().ok_or_else(|| invalid("not a JSON object"))?;
        if config.get("version").and_then(Value::as_u64) != Some(3) {
            return Err(invalid("only version 3 of the Build Output API is read"));
        }
        let mut spec = DeploySpec::empty(ConfigKind::BuildOutput);
        let (mut routes, mut moved) = (Vec::new(), Vec::new());
        for (key, value) in config {
            match key.as_str() {
                "routes" => {
                    let list = value.as_array().ok_or_else(|| invalid("routes is not a list"))?;
                    for (i, entry) in list.iter().enumerate() {
                        routes.extend(route(&mut spec, &format!("routes[{i}]"), entry)?);
                    }
                }
                "overrides" => moved = overrides(value)?,
                // The format's version (checked above), and which framework wrote it: nothing to apply.
                "version" | "framework" => {}
                "images" => settings::images(&mut spec, value)?,
                "crons" => spec.crons = settings::crons(value, false)?,
                other => spec.warn(FILE, other, "not applied yet"),
            }
        }
        let found = functions(&mut spec, files)?;
        if !found.names.is_empty() {
            // On Bun where every function but its edge ones asks for Bun; otherwise on Node, which hands Bun's to a Bun
            // beside it (decision 0159).
            let on_bun = !found.bun.is_empty() && !found.node;
            let command = if on_bun { weft_domain::OUTPUT_HOST_BUN_COMMAND } else { HOST_COMMAND }.to_owned();
            spec.services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
        }
        spec.build.output_directory = Some(format!("{DIR}/static").into());
        let output = BuildOutput {
            routes,
            functions: found.names,
            overrides: moved,
            time_limits: found.limits,
            cancels: found.cancels,
            // Vercel has no such key: a project says it of its own functions in platform.json.
            body_limits: BTreeMap::new(),
            prerenders: found.prerenders,
            bun: found.bun,
        };
        for route in output.compile().1 {
            spec.warn(FILE, "routes", &format!("left out, as the router cannot read the pattern {route}"));
        }
        spec.output = Some(output);
        Ok(Some(spec))
    }
}

#[cfg(test)]
#[path = "build_output_tests.rs"]
mod tests;
