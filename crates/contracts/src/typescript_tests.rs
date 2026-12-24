use super::*;

#[test]
fn web_sdk_has_every_operation_of_the_contract() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/sdk/src/");
    for (file, wanted) in [
        ("operations.ts", typescript()),
        ("marketplace-operations.ts", marketplace_operations_typescript()),
        ("webhook-events.ts", webhook_events_typescript()),
        ("webhook-operations.ts", webhook_operations_typescript()),
        ("operator-routes.ts", operator_routes_typescript()),
        ("hands-out.ts", hands_out_typescript()),
        ("clouds.ts", clouds_typescript()),
    ] {
        let path = format!("{dir}{file}");
        if std::env::var_os("WEFT_WRITE").is_some() {
            std::fs::write(&path, &wanted).unwrap();
        }
        let found = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            found == wanted,
            "web/sdk/src/{file} is not the contract's: run `WEFT_WRITE=1 cargo nextest run -p weft-contracts \
             typescript` and commit it"
        );
    }
}

#[test]
fn types_each_input_as_text_or_a_flag_and_marks_what_may_be_left_out() {
    let ts = typescript();
    assert!(
        ts.contains(r#""projects.create": { name: string; repo: string; root_directory?: string; production_branch?: string; dockerfile_path?: string; node_version?: string };"#),
        "{ts}"
    );
    assert!(ts.contains("dry_run?: boolean"), "deploys and variable changes take --dry-run");
    assert!(ts.contains(r#""projects.list": Record<string, never>;"#), "an operation that takes nothing");
}

#[test]
fn routes_carry_only_what_a_request_needs() {
    let ts = typescript();
    assert!(ts.contains(r#""logs.get": ["GET", "/v1/projects/{name}/logs", "after?", "lines?"],"#), "{ts}");
    assert!(ts.contains(r#""env.set": ["PUT", "/v1/projects/{name}/env/{key}", "value", "#), "{ts}");
    assert!(ts.contains(r#""projects.list": ["GET", "/v1/projects"],"#), "an operation that takes nothing");
    let routes =
        ts.split("export const ROUTES").nth(1).and_then(|t| t.split("};").next()).unwrap_or_default();
    assert!(!routes.contains("summary"), "no summaries in what every page carries");
}

#[test]
fn a_page_carries_no_route_no_session_may_take() {
    let (ours, operators, mkt, hooks) = (
        typescript(),
        operator_routes_typescript(),
        marketplace_operations_typescript(),
        webhook_operations_typescript(),
    );
    let routes =
        ours.split("export const ROUTES:").nth(1).and_then(|t| t.split("};").next()).unwrap_or_default();
    for op in OPERATIONS {
        let line = format!("  {}: [", quoted(op.id));
        if operator_only(op) || token_only(op) {
            assert!(operators.contains(&line) && !routes.contains(&line), "{} is no session's", op.id);
        } else if marketplace(op) {
            assert!(
                mkt.contains(&line) && !operators.contains(&line) && routes.contains("...MARKETPLACE_ROUTES"),
                "{} is marketplace's",
                op.id
            );
        } else if webhooks(op) {
            assert!(hooks.contains(&line) && routes.contains("...WEBHOOK_ROUTES"), "{} is webhooks'", op.id);
        } else {
            assert!(routes.contains(&line) && !operators.contains(&line), "{} is a session's", op.id);
        }
    }
    assert!(!ours.contains("OPERATOR_ROUTES"), "the operator's routes are a module of their own");
    assert!(
        operators.contains(r#""abuse.takedown": ["POST", "/v1/abuse/takedowns/{project}", "reason"],"#),
        "{operators}"
    );
}

/// The client reads a path's inputs from the path and asks for each, so none of them may be left out.
#[test]
fn every_input_in_a_path_is_required() {
    for op in OPERATIONS {
        for input in op.inputs.iter().filter(|input| in_path(op, input)) {
            assert!(input.required, "{} may leave out {}, which its path holds", op.id, input.name);
        }
    }
}
