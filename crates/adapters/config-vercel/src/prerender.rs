//! A function's `<path>.prerender-config.json` (decision 0148), read as `@vercel/build-utils`' `Prerender` writes it:
//! the Vercel CLI writes every field, `null` where unset, the fallback as an object naming its file; a builder of
//! its own may write only some, the fallback as the file's name. A field Weft cannot read is named in a warning and
//! left out; the function is still cached by what it can read.

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use weft_domain::{DeploySpec, Prerender};
use weft_ports::RepoFiles;

/// Fields that change how Vercel serves a prerender and that Weft does not apply.
const NOT_APPLIED: [&str; 4] =
    ["experimentalBypassFor", "chain", "experimentalStreamingLambdaPath", "partialFallback"];

/// The shortest bypass token Vercel accepts.
const SHORTEST_TOKEN: usize = 32;

/// The prerender config beside the function `name` (`dsg/index.html`) in `dir` (`.vercel/output/functions/dsg`),
/// if it has one; `prefix` is `dir` under the functions folder (`dsg/`).
pub(crate) fn read(
    spec: &mut DeploySpec,
    files: &dyn RepoFiles,
    (dir, prefix): (&str, &str),
    name: &str,
) -> Option<Prerender> {
    let base = name.rsplit('/').next().unwrap_or(name);
    let path = format!("{dir}/{base}.prerender-config.json");
    let bytes = files.read(&path)?;
    let at = format!("functions/{name}.prerender-config.json");
    let mut warn = |note: &str| spec.warn(crate::build_output::FILE, &at, note);
    let Ok(Value::Object(config)) = serde_json::from_slice::<Value>(&bytes) else {
        warn("not a JSON object: the function runs on every request");
        return None;
    };
    let set = |key: &str| config.get(key).filter(|value| !value.is_null());
    let mut prerender = Prerender::default();
    match set("expiration") {
        Some(Value::Bool(false)) => prerender.expiration = None,
        Some(value) if value.as_u64().is_some() => prerender.expiration = value.as_u64(),
        _ => warn(
            "its expiration is neither a number of seconds nor false: its answers are kept until the next deploy",
        ),
    }
    prerender.stale_expiration = set("staleExpiration").and_then(Value::as_u64);
    prerender.group = set("group").and_then(Value::as_u64).filter(|group| *group > 0);
    prerender.bypass_digest = match set("bypassToken").and_then(Value::as_str) {
        Some(token) if token.len() >= SHORTEST_TOKEN => Some(digest(token)),
        Some(_) => {
            warn(
                "its bypassToken is shorter than 32 characters, which Vercel refuses: nobody skips its cache",
            );
            None
        }
        None => None,
    };
    prerender.allow_query = set("allowQuery").map(|value| strings(value, &mut warn, "allowQuery"));
    // ast-grep-ignore: json-as-unwrap-or — Build Output prerender passQuery defaults false when omitted or wrong
    prerender.pass_query = set("passQuery").and_then(Value::as_bool).unwrap_or(false);
    prerender.allow_header = set("allowHeader").map(|value| strings(value, &mut warn, "allowHeader"));
    prerender.initial_headers =
        set("initialHeaders").and_then(Value::as_object).map(headers).unwrap_or_default();
    prerender.initial_status = set("initialStatus")
        .and_then(Value::as_u64)
        .and_then(|s| u16::try_from(s).ok())
        .filter(|s| *s >= 100);
    prerender.fallback = set("fallback").and_then(|value| fallback(files, (dir, prefix), value, &mut warn));
    for key in NOT_APPLIED {
        if set(key).is_some_and(|value| value != &Value::Bool(false)) {
            warn(&format!("{key} is not applied"));
        }
    }
    if set("onMiss").is_some_and(|value| value.as_str() != Some("sync")) {
        warn("onMiss is not applied: a page with no answer kept is rendered while the visitor waits");
    }
    Some(prerender)
}

/// The SHA-256 of `token`, in lowercase hex.
fn digest(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn strings(value: &Value, warn: &mut impl FnMut(&str), key: &str) -> Vec<String> {
    let listed =
        value.as_array().map(|list| list.iter().filter_map(Value::as_str).map(str::to_owned).collect());
    listed.unwrap_or_else(|| {
        warn(&format!("its {key} is not a list of names: none is listed"));
        Vec::new()
    })
}

fn headers(object: &Map<String, Value>) -> Vec<(String, String)> {
    object.iter().filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned()))).collect()
}

/// The fallback file under the functions folder: named as a string, or by an object's `fsPath`, in the config's own
/// folder; only plain names, and only a file that is there.
fn fallback(
    files: &dyn RepoFiles,
    (dir, prefix): (&str, &str),
    value: &Value,
    warn: &mut impl FnMut(&str),
) -> Option<String> {
    let named = value.as_str().or_else(|| value.get("fsPath").and_then(Value::as_str))?;
    let plain = !named.is_empty()
        && named
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != ".." && !part.contains('\\'));
    if !plain {
        warn("its fallback is not a file beside it: the first visitor waits for a render");
        return None;
    }
    if !files.exists(&format!("{dir}/{named}")) {
        warn(&format!("its fallback {named} is not there: the first visitor waits for a render"));
        return None;
    }
    Some(format!("{prefix}{named}"))
}

#[cfg(test)]
#[path = "prerender_tests.rs"]
mod tests;
