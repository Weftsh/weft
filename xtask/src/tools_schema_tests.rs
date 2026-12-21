//! Unit tests for keyless-tool SCHEMA_HINT ↔ REQUEST_SCHEMA_HINT parity.

use super::*;
use serde_json::json;

#[test]
fn this_tree_keeps_rust_and_ts_schema_hints_aligned() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    assert_eq!(shape(root), Vec::<String>::new(), "{:?}", shape(root));
}

#[test]
fn ts_object_literal_normalizes_numeric_separators_and_trailing_commas() {
    let text = r#"
export const REQUEST_SCHEMA_HINT = {
  type: "object",
  required: ["team_seats"],
  properties: {
    team_seats: { type: "integer", minimum: 1, maximum: 10_000 },
    monthly_bandwidth_gb: { type: "number", minimum: 0, maximum: 10_000_000 },
  },
} as const;
"#;
    let got = parse_ts_hint_for_test(text).expect("parse");
    assert_eq!(got["properties"]["team_seats"]["maximum"], json!(10_000));
    assert_eq!(got["properties"]["monthly_bandwidth_gb"]["maximum"], json!(10_000_000));
    assert_eq!(got["required"], json!(["team_seats"]));
}

#[test]
fn rust_raw_string_schema_hint_parses() {
    let text = r##"
//! `POST /api/tools/vps-size`: recommend a droplet.
const SCHEMA_HINT: &str = r#"{
  "type": "object",
  "required": ["framework"],
  "properties": {
    "framework": { "enum": ["next"] },
    "monthly_bandwidth_gb": { "type": "number", "minimum": 0, "maximum": 10000000 }
  }
}"#;
"##;
    let got = parse_rust_hint_for_test(text).expect("parse");
    assert_eq!(got["properties"]["monthly_bandwidth_gb"]["maximum"], json!(10_000_000));
}

#[test]
fn missing_maximum_is_reported() {
    let rust = json!({
        "type": "object",
        "required": ["team_seats"],
        "properties": {
            "team_seats": { "type": "integer", "minimum": 1 }
        }
    });
    let ts = json!({
        "type": "object",
        "required": ["team_seats"],
        "properties": {
            "team_seats": { "type": "integer", "minimum": 1, "maximum": 10000 }
        }
    });
    let problems = diff_for_test(&rust, &ts);
    assert!(problems.iter().any(|p| p.contains("maximum") && p.contains("team_seats")), "{problems:?}");
}

#[test]
fn description_and_examples_are_ignored() {
    let rust = json!({
        "type": "object",
        "properties": {
            "domain": { "type": "string", "minLength": 1, "maxLength": 253 }
        }
    });
    let ts = json!({
        "type": "object",
        "description": "prose only",
        "properties": {
            "domain": {
                "type": "string",
                "minLength": 1,
                "maxLength": 253,
                "description": "Custom hostname"
            }
        },
        "examples": [{ "domain": "www.shop.example" }]
    });
    assert_eq!(diff_for_test(&rust, &ts), Vec::<String>::new());
}

#[test]
fn integer_vs_number_is_reported() {
    let rust = json!({
        "type": "object",
        "required": ["team_seats", "monthly_bandwidth_gb"],
        "properties": {
            "function_invocations": { "type": "number", "minimum": 0 }
        }
    });
    let ts = json!({
        "type": "object",
        "required": ["team_seats", "monthly_bandwidth_gb"],
        "properties": {
            "function_invocations": { "type": "integer", "minimum": 0, "maximum": 1_000_000_000_000_i64 }
        }
    });
    let problems = diff_for_test(&rust, &ts);
    assert!(problems.iter().any(|p| p.contains("type")), "{problems:?}");
}

#[test]
fn prose_inside_oneof_branches_is_ignored() {
    let rust = json!({
        "type": "object",
        "properties": {
            "value": {
                "oneOf": [{ "type": "object" }, { "type": "string" }]
            }
        }
    });
    let ts = json!({
        "type": "object",
        "properties": {
            "value": {
                "oneOf": [
                    { "type": "object", "description": "structured" },
                    { "type": "string", "examples": ["ok"] }
                ]
            }
        }
    });
    assert_eq!(diff_for_test(&rust, &ts), Vec::<String>::new());
}

#[test]
fn oneof_presence_mismatch_is_reported_once() {
    let rust = json!({
        "type": "object",
        "properties": {
            "value": { "type": "string" }
        }
    });
    let ts = json!({
        "type": "object",
        "properties": {
            "value": {
                "type": "string",
                "oneOf": [{ "type": "string" }]
            }
        }
    });
    let problems = diff_for_test(&rust, &ts);
    let oneof = problems.iter().filter(|p| p.contains("oneOf")).count();
    assert_eq!(oneof, 1, "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("presence")), "{problems:?}");
}
