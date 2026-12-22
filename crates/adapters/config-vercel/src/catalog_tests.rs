//! Holds `skills/weft/vercel-json-keys.json` equal to what `apply()` does, so the weft.sh
//! compatibility checker (which imports that map) cannot drift from the real parser.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use serde_json::Value;
use weft_adapter_fakes::MemoryFiles;

use super::*;

fn catalog() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../skills/weft/vercel-json-keys.json");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    serde_json::from_str(&text).expect("vercel-json-keys.json must be valid JSON")
}

fn load_doc(json: &str) -> Result<DeploySpec, ConfigError> {
    VercelJson.load(&MemoryFiles::new(&[("vercel.json", json)])).map(|s| s.expect("present"))
}

fn warned(spec: &DeploySpec) -> BTreeSet<&str> {
    spec.warnings.iter().map(|w| w.key.as_str()).collect()
}

/// Minimal valid values so a supported key can be applied without a malformation error.
fn sample_for(key: &str) -> Value {
    match key {
        "buildCommand" | "installCommand" | "outputDirectory" | "devCommand" | "ignoreCommand" => {
            Value::String("x".into())
        }
        "framework" => Value::String("other".into()),
        "bunVersion" => Value::String("1.x".into()),
        "rewrites" | "redirects" => serde_json::json!([{ "source": "/a", "destination": "/b" }]),
        "headers" => {
            serde_json::json!([{ "source": "/(.*)", "headers": [{ "key": "X", "value": "1" }] }])
        }
        "cleanUrls" | "trailingSlash" => Value::Bool(true),
        "crons" => serde_json::json!([{ "path": "/a", "schedule": "0 0 * * *" }]),
        "functions" => serde_json::json!({ "api/*.js": { "maxDuration": 1 } }),
        "images" => serde_json::json!({ "sizes": [640] }),
        "git" => serde_json::json!({ "deploymentEnabled": true }),
        "build" => serde_json::json!({ "env": { "A": "1" } }),
        "env" => serde_json::json!({ "A": "1" }),
        "relatedProjects" => serde_json::json!(["a"]),
        other => panic!("catalog lists supported key `{other}` with no sample"),
    }
}

#[test]
fn catalog_supported_keys_apply_without_not_supported_warnings() {
    let catalog = catalog();
    let supported = catalog["supported"].as_array().expect("supported array");
    for key in supported {
        let key = key.as_str().expect("string");
        let doc = serde_json::json!({ key: sample_for(key) });
        let spec = load_doc(&doc.to_string()).unwrap_or_else(|e| panic!("{key}: {e}"));
        let bad: Vec<_> =
            spec.warnings.iter().filter(|w| w.key == key && w.message.contains("not supported")).collect();
        assert!(bad.is_empty(), "{key} should be supported, got {bad:?}");
    }
}

#[test]
fn catalog_mapped_keys_warn_with_the_catalog_message() {
    let catalog = catalog();
    let mapped = catalog["mapped"].as_object().expect("mapped object");
    for (key, entry) in mapped {
        let message = entry["message"].as_str().expect("message");
        let doc = serde_json::json!({ key: ["iad1"] });
        let spec = load_doc(&doc.to_string()).unwrap_or_else(|e| panic!("{key}: {e}"));
        assert!(
            spec.warnings.iter().any(|w| w.key == *key && w.message == message),
            "{key} should warn `{message}`, got {:?}",
            spec.warnings
        );
    }
}

#[test]
fn catalog_silent_keys_leave_no_warnings() {
    let catalog = catalog();
    for key in catalog["silent"].as_array().expect("silent") {
        let key = key.as_str().unwrap();
        let doc = serde_json::json!({ key: "https://example.test/schema.json" });
        let spec = load_doc(&doc.to_string()).unwrap();
        assert!(warned(&spec).is_empty(), "{key} must be silent, got {:?}", spec.warnings);
    }
}

#[test]
fn catalog_fatal_services_stops_the_deploy() {
    let catalog = catalog();
    assert!(catalog["fatal"].get("services").is_some());
    let err = load_doc(r#"{"services":{"api":{}}}"#).unwrap_err();
    let ConfigError::Invalid { message, .. } = err;
    assert!(message.contains("services"), "{message}");
}

#[test]
fn catalog_nested_function_keys_are_mapped_and_unknown_is_unsupported() {
    let catalog = catalog();
    let mapped = catalog["nested"]["functions"]["mapped"].as_object().unwrap();
    let spec = load_doc(
        r#"{"functions":{"api/*.js":{"maxDuration":10,"memory":1024,"maxBodySize":50,"runtime":"edge"}}}"#,
    )
    .unwrap();
    for (name, said) in mapped {
        let key = format!("functions.api/*.js.{name}");
        assert!(
            spec.warnings.iter().any(|w| w.key == key && w.message == said["message"].as_str().unwrap()),
            "{key}: {:?}",
            spec.warnings
        );
    }
    assert!(
        spec.warnings
            .iter()
            .any(|w| w.key == "functions.api/*.js.runtime" && w.message.contains("not supported")),
        "{:?}",
        spec.warnings
    );
}

#[test]
fn unknown_top_level_key_is_unsupported_as_the_checker_expects() {
    let spec = load_doc(r#"{"kv":{},"edge":{}}"#).unwrap();
    assert_eq!(warned(&spec), BTreeSet::from(["edge", "kv"]));
}
