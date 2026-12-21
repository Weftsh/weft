//! Holds every keyless micro-tool's Rust `SCHEMA_HINT` equal to its TypeScript `REQUEST_SCHEMA_HINT`
//! (type, required, property keys, and each property's type / enum / bounds / default / oneOf).
//! Prose `description` and `examples` are ignored. Stops agents and the widget advertising different
//! request contracts (PR #79 / WEF-64, and earlier WEF-62).

#[path = "tools_schema_parse.rs"]
mod parse;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use parse::{extract_rust_schema_hint, extract_ts_request_schema, tool_slug_from_rust};

const RUST_TOOLS: &str = "bins/control-plane/src/http/tools";
const TS_TOOLS: &str = "web/site/src/tools";

/// Keys compared with raw equality (prose and examples left out). `required` and `oneOf` are
/// handled separately so array order / prose inside branches do not false-positive.
const COMPARED: &[&str] =
    &["type", "enum", "minimum", "maximum", "minLength", "maxLength", "default"];

/// Problems when a Rust `SCHEMA_HINT` and its TS `REQUEST_SCHEMA_HINT` disagree, or one side is missing.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let rust = match rust_hints(root) {
        Ok(hints) => hints,
        Err(error) => return vec![error],
    };
    let ts = match ts_hints(root) {
        Ok(hints) => hints,
        Err(error) => return vec![error],
    };
    let mut problems = Vec::new();
    let mut seen = BTreeSet::new();
    for (slug, rust_schema, rust_path) in &rust {
        seen.insert(slug.clone());
        let Some((ts_schema, ts_path)) = ts.get(slug) else {
            problems.push(format!(
                "{rust_path}: SCHEMA_HINT for /api/tools/{slug} has no matching {TS_TOOLS}/{slug}/schema.ts \
                 REQUEST_SCHEMA_HINT"
            ));
            continue;
        };
        problems.extend(diff_schemas(slug, rust_path, rust_schema, ts_path, ts_schema));
    }
    for (slug, (_, ts_path)) in &ts {
        if seen.contains(slug) {
            continue;
        }
        problems.push(format!(
            "{ts_path}: REQUEST_SCHEMA_HINT for /api/tools/{slug} has no matching Rust SCHEMA_HINT under {RUST_TOOLS}"
        ));
    }
    problems
}

fn rust_hints(root: &Path) -> Result<Vec<(String, Value, String)>, String> {
    let dir = root.join(RUST_TOOLS);
    let entries = std::fs::read_dir(&dir).map_err(|error| format!("{RUST_TOOLS}: {error}"))?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.ends_with("_tests.rs") || name == "mod.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let Some(raw) = extract_rust_schema_hint(&text) else { continue };
        let rel = path.strip_prefix(root).unwrap_or(&path).display().to_string();
        let slug = tool_slug_from_rust(&text).ok_or_else(|| {
            format!("{rel}: SCHEMA_HINT present but no `/api/tools/<slug>` in the module docs")
        })?;
        let schema: Value =
            serde_json::from_str(&raw).map_err(|error| format!("{rel}: SCHEMA_HINT is not JSON: {error}"))?;
        out.push((slug, schema, rel));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn ts_hints(root: &Path) -> Result<BTreeMap<String, (Value, String)>, String> {
    let dir = root.join(TS_TOOLS);
    let entries = std::fs::read_dir(&dir).map_err(|error| format!("{TS_TOOLS}: {error}"))?;
    let mut out = BTreeMap::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let slug = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
        let schema_path = path.join("schema.ts");
        if !schema_path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&schema_path)
            .map_err(|error| format!("{}: {error}", schema_path.display()))?;
        if !text.contains("REQUEST_SCHEMA_HINT") {
            continue;
        }
        let rel = schema_path.strip_prefix(root).unwrap_or(&schema_path).display().to_string();
        let raw = extract_ts_request_schema(&text)
            .ok_or_else(|| format!("{rel}: could not read REQUEST_SCHEMA_HINT object literal"))?;
        let schema: Value = serde_json::from_str(&raw).map_err(|error| {
            format!("{rel}: REQUEST_SCHEMA_HINT is not JSON after normalize: {error}\n{raw}")
        })?;
        out.insert(slug, (schema, rel));
    }
    Ok(out)
}

fn diff_schemas(slug: &str, rust_path: &str, rust: &Value, ts_path: &str, ts: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    let prefix = format!("/api/tools/{slug}: {rust_path} SCHEMA_HINT vs {ts_path} REQUEST_SCHEMA_HINT");
    compare_root(&prefix, rust, ts, &mut problems);
    problems
}

fn compare_root(prefix: &str, rust: &Value, ts: &Value, problems: &mut Vec<String>) {
    let (Some(r), Some(t)) = (rust.as_object(), ts.as_object()) else {
        if rust != ts {
            problems.push(format!("{prefix}: root differs: rust={rust:?} ts={ts:?}"));
        }
        return;
    };
    for key in COMPARED {
        match (r.get(*key), t.get(*key)) {
            (None, None) => {}
            (Some(a), Some(b)) if a == b => {}
            (a, b) => problems.push(format!("{prefix}: root `{key}` differs: rust={a:?} ts={b:?}")),
        }
    }
    let rust_required = string_set(r.get("required"));
    let ts_required = string_set(t.get("required"));
    if rust_required != ts_required {
        problems.push(format!("{prefix}: `required` differs: rust={rust_required:?} ts={ts_required:?}"));
    }
    let rust_props = r.get("properties").and_then(Value::as_object);
    let ts_props = t.get("properties").and_then(Value::as_object);
    match (rust_props, ts_props) {
        (None, None) => {}
        (Some(rp), Some(tp)) => {
            let rust_keys: BTreeSet<_> = rp.keys().cloned().collect();
            let ts_keys: BTreeSet<_> = tp.keys().cloned().collect();
            if rust_keys != ts_keys {
                problems.push(format!("{prefix}: property keys differ: rust={rust_keys:?} ts={ts_keys:?}"));
            }
            for key in rust_keys.intersection(&ts_keys) {
                if let (Some(rust_prop), Some(ts_prop)) = (rp.get(key), tp.get(key)) {
                    compare_property(prefix, key, rust_prop, ts_prop, problems);
                }
            }
        }
        (a, b) => problems.push(format!("{prefix}: `properties` presence differs: rust={a:?} ts={b:?}")),
    }
}

fn compare_property(prefix: &str, name: &str, rust: &Value, ts: &Value, problems: &mut Vec<String>) {
    let (Some(r), Some(t)) = (rust.as_object(), ts.as_object()) else {
        if rust != ts {
            problems.push(format!("{prefix}: properties.{name} differs: rust={rust:?} ts={ts:?}"));
        }
        return;
    };
    let path = format!("properties.{name}");
    for key in COMPARED {
        match (r.get(*key), t.get(*key)) {
            (None, None) => {}
            (Some(a), Some(b)) if numbers_equal(a, b) || a == b => {}
            (a, b) => problems.push(format!("{prefix}: {path}.{key} differs: rust={a:?} ts={b:?}")),
        }
    }
    match (r.get("oneOf"), t.get("oneOf")) {
        (None, None) => {}
        (Some(Value::Array(ra)), Some(Value::Array(ta))) => {
            if ra.len() != ta.len() {
                problems.push(format!(
                    "{prefix}: {path}.oneOf length differs: rust={} ts={}",
                    ra.len(),
                    ta.len()
                ));
            } else {
                for (i, (a, b)) in ra.iter().zip(ta.iter()).enumerate() {
                    compare_oneof_entry(prefix, &format!("{path}.oneOf[{i}]"), a, b, problems);
                }
            }
        }
        (a, b) => {
            problems.push(format!("{prefix}: {path}.oneOf presence differs: rust={a:?} ts={b:?}"));
        }
    }
}

fn compare_oneof_entry(prefix: &str, path: &str, rust: &Value, ts: &Value, problems: &mut Vec<String>) {
    let (Some(r), Some(t)) = (rust.as_object(), ts.as_object()) else {
        if rust != ts {
            problems.push(format!("{prefix}: {path} differs: rust={rust:?} ts={ts:?}"));
        }
        return;
    };
    for key in COMPARED {
        match (r.get(*key), t.get(*key)) {
            (None, None) => {}
            (Some(a), Some(b)) if a == b => {}
            (a, b) => problems.push(format!("{prefix}: {path}.{key} differs: rust={a:?} ts={b:?}")),
        }
    }
}

fn numbers_equal(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() < f64::EPSILON,
        _ => false,
    }
}

fn string_set(value: Option<&Value>) -> BTreeSet<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
pub(crate) use parse::{parse_rust_hint_for_test, parse_ts_hint_for_test};

#[cfg(test)]
pub(crate) fn diff_for_test(rust: &Value, ts: &Value) -> Vec<String> {
    diff_schemas("test-tool", "rust.rs", rust, "schema.ts", ts)
}

#[cfg(test)]
#[path = "tools_schema_tests.rs"]
mod tests;
