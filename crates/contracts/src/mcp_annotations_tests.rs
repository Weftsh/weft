use std::fmt::Write as _;

use super::*;
use crate::answers::{ANSWERS, Schemas};
use crate::{Method, OPERATIONS, secrets};

/// What a client is told about the tool named `tool`.
fn hints(tool: &str) -> Annotations {
    for_operation(
        OPERATIONS.iter().find(|op| op.mcp_tool == tool).unwrap_or_else(|| panic!("no tool {tool}")),
    )
}

/// The secrets are `secrets::HANDS_OUT`'s, which the session check and the activity log read too, so an operation is on both
/// lists or on neither.
#[test]
fn a_tool_that_hands_out_a_secret_says_so_and_is_never_marked_read_only() {
    for op in OPERATIONS {
        let does = op.effect.does;
        assert_eq!(
            does == Does::HandsOut,
            secrets::handed_out_by(op.id).is_some(),
            "{} says it {does:?}",
            op.id
        );
    }
    for tool in ["pull_env", "export_env", "get_install_script"] {
        assert!(
            !hints(tool).read_only_hint && hints(tool).destructive_hint,
            "{tool}: a secret out is out for good"
        );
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
                 create_share_link rotate_app_key rotate_server_key rollback set_env backup_marketplace_service \
                 restore_marketplace_service create_webhook rotate_webhook_secret test_webhook";
    for tool in again.split_whitespace() {
        assert!(!hints(tool).idempotent_hint, "{tool} asked twice happens twice");
    }
    // The honest ones beside them: asked twice, they leave things as once did.
    for tool in ["promote_deployment", "update_project", "destroy_server", "unset_env", "allow_access"] {
        assert!(hints(tool).idempotent_hint, "{tool}");
    }
}

#[test]
fn what_cannot_be_taken_back_is_marked_destructive() {
    let takes_away = "run_command set_env copy_env_from connect_storage upload_blob rotate_app_key \
                      rotate_server_key promote_deployment rollback update_project make_private allow_addresses \
                      set_rate_limit drain_server set_cloud_limit delete_project stop_project destroy_server unset_env \
                      update_webhook delete_webhook rotate_webhook_secret";
    for tool in takes_away.split_whitespace() {
        assert!(hints(tool).destructive_hint, "{tool} replaces or takes away what is there");
    }
    let lets_in = "add_member create_token create_bypass_token create_share_link allow_access connect_server \
                   add_to_network create_webhook";
    for tool in lets_in.split_whitespace() {
        assert!(
            hints(tool).destructive_hint,
            "{tool} lets somebody in, who may do anything before they are taken out"
        );
    }
    let marketplace = "restore_marketplace_service unlink_marketplace_service delete_marketplace_service \
                       configure_marketplace_backup link_marketplace_service";
    for tool in marketplace.split_whitespace() {
        assert!(hints(tool).destructive_hint, "{tool} loses or replaces data, a bucket's key or a variable");
    }
    for tool in ["deploy", "create_project", "add_domain", "create_network", "get_whole_log", "list_projects"]
    {
        assert!(!hints(tool).destructive_hint, "{tool} takes nothing away");
    }
}

#[test]
fn what_strangers_write_is_marked_as_the_open_world() {
    for tool in ["get_logs", "get_build_log", "get_run", "get_whole_log", "get_full_metrics", "list_abuse"] {
        assert!(hints(tool).open_world_hint, "{tool} brings back what somebody outside the team wrote");
    }
    assert!(hints("deploy").open_world_hint && !hints("list_members").open_world_hint);
}

/// The fields of an answer that hold words somebody outside the team can write: a line of a log or a command's output, a
/// commit's message, the end of a failed build's output, a report of abuse, the name of a file an app's visitor gave it.
const STRANGERS_WRITE: [&str; 8] =
    ["text", "commit_title", "commit_body", "error", "log", "details", "contact", "BlobView.path"];

/// Read from every answer's own schema, so an operation that comes to answer such a field, or a new one that does, is
/// marked, and what is marked still holds one.
#[test]
fn an_operation_that_answers_a_strangers_words_says_so() {
    for op in OPERATIONS {
        let mut schemas = Schemas::new();
        ANSWERS.iter().find(|answer| answer.id == op.id).unwrap().body.schema(&mut schemas);
        let written = schemas.iter().find_map(|(name, schema)| {
            let parts = schema["allOf"].as_array().into_iter().flatten().chain([schema]);
            let mut fields =
                parts.flat_map(|part| part["properties"].as_object().into_iter().flatten().map(|(f, _)| f));
            fields
                .find(|f| STRANGERS_WRITE.iter().any(|w| *w == f.as_str() || *w == format!("{name}.{f}")))
                .map(|field| format!("{name}.{field}"))
        });
        assert_eq!(op.effect.strangers, written.is_some(), "{} answers {written:?}", op.id);
    }
}

/// What HTTP says of a method holds for what an operation says of itself: a `GET` changes nothing, a `PUT` replaces
/// whatever was there, and a `DELETE` takes away (but for the one that takes away a takedown).
#[test]
fn an_operations_effect_is_what_its_method_says() {
    for op in OPERATIONS {
        let does = op.effect.does;
        let fits = match op.method {
            Method::Get => {
                matches!(does, Does::Reads | Does::Links | Does::HandsOut) && !op.effect.every_time
            }
            Method::Put => does == Does::Overwrites,
            Method::Delete => does == Does::Overwrites || op.id == "abuse.restore",
            Method::Post => does != Does::Reads || op.id == "clouds.sizes_for_token",
        };
        assert!(fits, "{} {} says it {does:?}", op.method.as_str(), op.id);
    }
}

/// What is wrong with a tool's title, which a person reads in a list of all of them.
fn fault(title: &str) -> Option<&'static str> {
    if !title.starts_with(|first: char| first.is_uppercase()) {
        return Some("it starts with no capital letter, or is empty");
    }
    if title.contains('_') {
        return Some("it is a tool's name, not words");
    }
    if title.split(' ').any(str::is_empty) || title.contains(|c: char| c.is_whitespace() && c != ' ') {
        return Some("it has a space at an end, two in a row, or one that is no plain space");
    }
    (title.chars().count() > 50).then_some("it is over 50 characters")
}

#[test]
fn every_tool_has_a_title_of_its_own_in_words() {
    let operations = OPERATIONS.iter().map(|op| (op.mcp_tool, op.title));
    let keyless = crate::keyless_mcp::KEYLESS_TOOLS.iter().map(|tool| (tool.name, tool.title));
    let mut titled = std::collections::BTreeMap::new();
    for (tool, title) in operations.chain(keyless) {
        assert_eq!(fault(title), None, "{tool}: {title:?}");
        // Two that differ in capitals alone read as one.
        if let Some(other) = titled.insert(title.to_lowercase(), tool) {
            panic!("{tool} and {other} are both {title:?}");
        }
    }
}

#[test]
fn a_title_that_is_no_title_is_told() {
    let long = format!("L{}", "o".repeat(50));
    for bad in ["", " ", "list projects", "1 project", "List_projects", "list_projects", " List projects"]
        .into_iter()
        .chain(["List projects ", "List  projects", "List\tprojects", "List projects\n", long.as_str()])
    {
        assert!(fault(bad).is_some(), "{bad:?}");
    }
    for good in ["List projects", "Deploy", &long[..50]] {
        assert_eq!(fault(good), None, "{good:?}");
    }
}

/// The newest revision lists the same tools (`mcp_newest_tests`).
#[test]
fn every_list_says_a_tools_title_twice_in_the_same_words() {
    use crate::mcp::{Surface, listed};
    for surface in [Surface::Stdio, Surface::Http, Surface::Reader, Surface::Keyless] {
        let tools = listed(surface);
        assert!(!tools.is_empty(), "{surface:?}");
        for tool in tools {
            assert!(tool["title"].is_string(), "{surface:?}: {tool}");
            assert_eq!(tool["title"], tool["annotations"]["title"], "{surface:?}: {tool}");
        }
    }
}

/// `crates/contracts/mcp-tools.md` is what the directories' reviewers are sent, and what a change to a tool's title or
/// hints shows up in.
#[test]
fn mcp_tools_md_says_what_clients_are_told() {
    let operations = OPERATIONS.iter().map(|op| (op.mcp_tool, for_operation(op)));
    let keyless = crate::keyless_mcp::KEYLESS_TOOLS.iter().map(|tool| (tool.name, tool.annotations()));
    let mut wanted = String::from(
        "# What each MCP tool tells a client about itself\n\n\
         Made from `Operation::title` and `Operation::effect` in this crate's catalog: after changing one, run \
         `WEFT_WRITE=1 cargo nextest run -p weft-contracts mcp_tools` (a test fails until you do).\n\n\
         | Tool | Title | `readOnlyHint` | `destructiveHint` | `idempotentHint` | `openWorldHint` |\n\
         | --- | --- | --- | --- | --- | --- |\n",
    );
    let word = |hint: bool| if hint { "yes" } else { "no" };
    for (tool, hints) in operations.chain(keyless) {
        let _ = writeln!(
            wanted,
            "| `{tool}` | {} | {} | {} | {} | {} |",
            hints.title,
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
