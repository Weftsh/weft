use std::fmt::Write as _;

use super::*;
use crate::answers::{ANSWERS, Schemas};
use crate::{Method, OPERATIONS};

/// What a client is told about the tool named `tool`.
fn hints(tool: &str) -> Annotations {
    for_operation(
        OPERATIONS.iter().find(|op| op.mcp_tool == tool).unwrap_or_else(|| panic!("no tool {tool}")),
    )
}

#[test]
fn no_tool_that_hands_out_a_secret_is_marked_read_only() {
    for tool in
        ["pull_env", "export_env", "get_install_script", "blob_url", "get_whole_log", "get_full_metrics"]
    {
        assert!(!hints(tool).read_only_hint, "{tool} hands out a secret, or a link that opens something");
    }
}

/// A link that stops working after a while opens something for whoever holds it until then: whatever answers one is
/// asked for by a person, never run as a harmless read.
#[test]
fn no_tool_that_answers_a_link_good_for_a_while_is_marked_read_only() {
    let mut links = 0;
    for op in OPERATIONS {
        let mut schemas = Schemas::new();
        ANSWERS.iter().find(|answer| answer.id == op.id).unwrap().body.schema(&mut schemas);
        let has = |schema: &Value, field: &str| schema["properties"].get(field).is_some();
        if schemas.values().any(|schema| has(schema, "url") && has(schema, "expires_at")) {
            links += 1;
            assert!(!for_operation(op).read_only_hint, "{} answers a link good for a while", op.mcp_tool);
        }
    }
    assert!(links >= 4, "the links' fields are named otherwise now: {links}");
}

#[test]
fn a_write_that_repeats_without_its_key_is_not_marked_idempotent() {
    let again = "create_server connect_server create_token run_command enqueue_job deploy create_bypass_token \
                 create_share_link rotate_app_key rotate_server_key rollback set_env";
    for tool in again.split_whitespace() {
        assert!(!hints(tool).idempotent_hint, "{tool} asked twice happens twice");
    }
    // The honest ones beside them: asked twice, they leave things as once did.
    for tool in ["promote_deployment", "update_project", "destroy_server", "unset_env", "allow_access"] {
        assert!(hints(tool).idempotent_hint, "{tool}");
    }
}

#[test]
fn running_a_command_and_overwriting_a_variable_are_marked_destructive() {
    let takes_away = "run_command set_env copy_env_from connect_storage upload_blob rotate_app_key \
                      rotate_server_key promote_deployment rollback update_project make_private allow_addresses \
                      set_rate_limit drain_server set_cloud_limit delete_project destroy_server unset_env";
    for tool in takes_away.split_whitespace() {
        assert!(hints(tool).destructive_hint, "{tool} replaces or takes away what is there");
    }
    for tool in ["deploy", "create_project", "add_domain", "create_token", "list_projects"] {
        assert!(!hints(tool).destructive_hint, "{tool} takes nothing away");
    }
}

#[test]
fn what_strangers_write_is_marked_as_the_open_world() {
    for tool in ["get_logs", "get_build_log", "get_run", "get_whole_log", "get_full_metrics", "list_abuse"] {
        assert!(hints(tool).open_world_hint, "{tool} brings back what somebody outside the team wrote");
    }
    assert!(hints("deploy").open_world_hint && !hints("list_projects").open_world_hint);
}

/// What HTTP says of a method holds for what an operation says of itself: a `GET` changes nothing, a `PUT` replaces
/// whatever was there, and a `DELETE` takes away (but for the one that takes away a takedown).
#[test]
fn an_operations_effect_is_what_its_method_says() {
    for op in OPERATIONS {
        let does = op.effect.does;
        let fits = match op.method {
            Method::Get => matches!(does, Does::Reads | Does::HandsOut) && !op.effect.every_time,
            Method::Put => does == Does::Overwrites,
            Method::Delete => does == Does::Overwrites || op.id == "abuse.restore",
            Method::Post => does != Does::Reads || op.id == "clouds.sizes_for_token",
        };
        assert!(fits, "{} {} says it {does:?}", op.method.as_str(), op.id);
    }
}

/// `crates/contracts/mcp-tools.md` is what the directories' reviewers are sent, and what a change to a tool's hints shows
/// up in.
#[test]
fn mcp_tools_md_says_what_clients_are_told() {
    let operations = OPERATIONS.iter().map(|op| (op.mcp_tool, for_operation(op)));
    let keyless = crate::keyless_mcp::KEYLESS_TOOLS.iter().map(|tool| (tool.name, keyless_read_only()));
    let mut wanted = String::from(
        "# What each MCP tool tells a client about itself\n\n\
         Made from `Operation::effect` in this crate's catalog: after changing one, run \
         `WEFT_WRITE=1 cargo nextest run -p weft-contracts mcp_tools` (a test fails until you do).\n\n\
         | Tool | `readOnlyHint` | `destructiveHint` | `idempotentHint` | `openWorldHint` |\n\
         | --- | --- | --- | --- | --- |\n",
    );
    let word = |hint: bool| if hint { "yes" } else { "no" };
    for (tool, hints) in operations.chain(keyless) {
        let _ = writeln!(
            wanted,
            "| `{tool}` | {} | {} | {} | {} |",
            word(hints.read_only_hint),
            word(hints.destructive_hint),
            word(hints.idempotent_hint),
            word(hints.open_world_hint)
        );
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/mcp-tools.md");
    if std::env::var_os("WEFT_WRITE").is_some() {
        std::fs::write(path, &wanted).unwrap();
    }
    let found = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        found == wanted,
        "mcp-tools.md is not the catalog's: run what it says at its top, and read the diff"
    );
}
