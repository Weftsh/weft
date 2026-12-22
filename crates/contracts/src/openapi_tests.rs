use serde_json::json;

use super::*;
use crate::conform::fits;
use crate::operations::operation_for;
use crate::{EnvChanged, MinuteView, TokenRevoked};

#[test]
fn docs_openapi_json_is_the_contracts_document() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/openapi.json");
    let wanted = written();
    if std::env::var_os("WEFT_WRITE").is_some() {
        std::fs::write(path, &wanted).unwrap();
    }
    let found = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        found == wanted,
        "docs/openapi.json is not the contract's: run `WEFT_WRITE=1 cargo nextest run -p weft-contracts openapi` and \
         commit it"
    );
}

#[test]
fn lists_every_operation_once_under_its_path_and_method() {
    let document = document();
    for op in OPERATIONS {
        let found = &document["paths"][op.path][op.method.as_str().to_lowercase()];
        assert_eq!(found["operationId"], op.id, "{} {}", op.method.as_str(), op.path);
        assert_eq!(found["x-weft-mcp-tool"], op.mcp_tool);
        assert!(found["responses"]["default"].is_object(), "{}: every refusal is an ApiError", op.id);
    }
    let listed: usize =
        document["paths"].as_object().unwrap().values().map(|item| item.as_object().unwrap().len()).sum();
    assert_eq!(listed, OPERATIONS.len());
}

#[test]
fn every_reference_names_a_schema_the_document_holds() {
    fn walk(document: &Value, value: &Value, found: &mut usize) {
        match value {
            Value::Object(fields) => {
                if let Some(Value::String(reference)) = fields.get("$ref") {
                    let pointer = reference.strip_prefix('#').unwrap();
                    assert!(document.pointer(pointer).is_some(), "{reference} is not in the document");
                    *found += 1;
                }
                fields.values().for_each(|value| walk(document, value, found));
            }
            Value::Array(items) => items.iter().for_each(|value| walk(document, value, found)),
            _ => {}
        }
    }
    let document = document();
    let mut found = 0;
    walk(&document, &document, &mut found);
    assert!(found > OPERATIONS.len(), "every answer refers to a schema: {found}");
}

#[test]
fn takes_each_input_where_the_api_reads_it() {
    let document = document();
    let set = &document["paths"]["/v1/projects/{name}/env/{key}"]["put"];
    let names: Vec<&str> =
        set["parameters"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert!(
        names.contains(&"name") && names.contains(&"key") && names.contains(&"idempotency-key"),
        "{names:?}"
    );
    let body = &set["requestBody"]["content"]["application/json"]["schema"];
    assert_eq!(body["properties"]["dry_run"]["type"], "boolean");
    assert_eq!(body["additionalProperties"], false);
    let list = &document["paths"]["/v1/projects/{name}/deployments"]["get"];
    assert!(list.get("requestBody").is_none(), "a GET takes its inputs in the query");
}

#[test]
fn an_answer_fits_only_with_every_field_named_and_of_its_type() {
    let document = document();
    let revoked = serde_json::to_value(TokenRevoked { id: "tok_1".into(), revoked: true }).unwrap();
    assert_eq!(answer_fits(&document, "tokens.revoke", 200, &revoked), Ok(()));

    let extra = json!({ "id": "tok_1", "revoked": true, "secret": "x" });
    let err = answer_fits(&document, "tokens.revoke", 200, &extra).unwrap_err();
    assert!(err.contains("`secret` is a field the document does not name"), "{err}");

    let missing = json!({ "id": "tok_1" });
    assert!(
        answer_fits(&document, "tokens.revoke", 200, &missing).unwrap_err().contains("`revoked` is missing")
    );

    let wrong = json!({ "id": "tok_1", "revoked": "yes" });
    assert!(answer_fits(&document, "tokens.revoke", 200, &wrong).unwrap_err().contains("is not boolean"));
}

#[test]
fn a_status_the_document_does_not_list_is_refused_when_it_says_success() {
    let document = document();
    let revoked = json!({ "id": "tok_1", "revoked": true });
    let err = answer_fits(&document, "tokens.revoke", 201, &revoked).unwrap_err();
    assert!(err.contains("answered 201"), "{err}");
    let refusal = json!({ "code": "not_found", "message": "no such token" });
    assert_eq!(answer_fits(&document, "tokens.revoke", 404, &refusal), Ok(()));
    assert!(answer_fits(&document, "tokens.revoke", 404, &revoked).is_err(), "a refusal is an ApiError");
}

#[test]
fn a_variable_change_answers_what_it_left_out_as_absent() {
    let document = document();
    let changed = EnvChanged {
        name: "API_URL".into(),
        environments: vec!["production".into()],
        replaced: vec![],
        unchanged: vec![],
        removed_from: vec![],
        removed: None,
        dry_run: false,
        redeploys: vec![],
        kept: vec![],
    };
    let value = serde_json::to_value(changed).unwrap();
    assert_eq!(answer_fits(&document, "env.set", 200, &value), Ok(()));
}

#[test]
fn a_flattened_minute_fits_with_its_totals_beside_its_time() {
    let minute = MinuteView { at: 60_000, totals: Default::default() };
    let value = json!({ "minutes": [serde_json::to_value(minute).unwrap()] });
    let schema = json!({ "type": "object", "properties": { "minutes": {
        "type": "array", "items": { "$ref": "#/components/schemas/MinuteView" } } } });
    let mut kept = document();
    let mut schemas = crate::answers::Schemas::new();
    crate::answers::keep::<MinuteView>(&mut schemas);
    kept["components"]["schemas"]["MinuteView"] = schemas["MinuteView"].clone();
    kept["components"]["schemas"]["MinuteTotals"] = schemas["MinuteTotals"].clone();
    assert_eq!(fits(&kept, &schema, &value), Ok(()));
    let extra = json!({ "minutes": [{ "at": 1, "requests": 1, "nonsense": 2 }] });
    assert!(fits(&kept, &schema, &extra).is_err());
}

#[test]
fn exactly_one_shape_of_a_choice_must_fit() {
    let document = json!({});
    let schema = json!({ "oneOf": [
        { "type": "object", "properties": { "kind": { "enum": ["files"] }, "directory": { "type": "string" } },
          "required": ["kind"] },
        { "type": "object", "properties": { "kind": { "enum": ["server"] }, "command": { "type": "string" } },
          "required": ["kind", "command"] },
    ] });
    assert_eq!(fits(&document, &schema, &json!({ "kind": "server", "command": "npm start" })), Ok(()));
    assert!(fits(&document, &schema, &json!({ "kind": "server" })).is_err());
    assert!(fits(&document, &schema, &json!({ "kind": "files", "command": "x" })).is_err());
}

#[test]
fn finds_the_operation_a_request_is_for() {
    let id = |method, path| operation_for(method, path).map(|op| op.id);
    assert_eq!(id("GET", "/v1/projects/shop/deployments?limit=5"), Some("deployments.list"));
    assert_eq!(id("POST", "/v1/projects/shop/deployments"), Some("deployments.create"));
    assert_eq!(id("PUT", "/v1/projects/shop/env/API_URL"), Some("env.set"));
    assert_eq!(id("GET", "/v1/projects/shop/blobs/url"), Some("blobs.url"));
    assert_eq!(id("GET", "/v1/projects//deployments"), None, "a placeholder holds something");
    assert_eq!(id("GET", "/v1/agent/claim"), None, "agents' routes are not the API's");
}

/// A person points a custom domain's A record at an address by hand, and only they can point it elsewhere: whatever ends
/// an address says which domains, before the provider hands it to another customer (decisions 0071 and 0086).
#[test]
fn every_operation_that_ends_an_address_answers_the_domains_to_point_elsewhere() {
    let document = document();
    // Refused while a server Weft made or an edge address stands there, so it ends none.
    let ends_none = ["clouds.disconnect"];
    let mut held = Vec::new();
    for operation in OPERATIONS {
        let (of, does) = operation.id.split_once('.').unwrap();
        let ends = ["destroy", "disable", "disconnect", "drain", "remove"].contains(&does);
        if !ends || !["servers", "edge", "clouds"].contains(&of) || ends_none.contains(&operation.id) {
            continue;
        }
        let method = operation.method.as_str().to_lowercase();
        let answer = &document["paths"][operation.path][method]["responses"]["200"];
        let name = answer["content"]["application/json"]["schema"]["$ref"].as_str().unwrap();
        let schema = &document["components"]["schemas"][name.rsplit('/').next().unwrap()];
        assert!(schema["properties"]["repoint"].is_object(), "{} answers no `repoint`", operation.id);
        held.push(operation.id);
    }
    held.sort_unstable();
    assert_eq!(held, ["edge.disable", "servers.destroy", "servers.drain", "servers.remove"]);
}

#[test]
fn the_document_names_its_version_and_licence() {
    let document = document();
    assert_eq!(document["openapi"], "3.1.0");
    assert_eq!(document["info"]["version"], crate::version::VERSION);
    assert_eq!(document["info"]["license"]["identifier"], "FSL-1.1-ALv2");
}
