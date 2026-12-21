//! The contract as TypeScript, for `web/sdk` (decision 0042): every operation's method, path and inputs, and the
//! type of what each takes, so the dashboard can call only what the API, CLI and MCP also offer. A test holds
//! `web/sdk/src/operations.ts`, `web/sdk/src/operator-routes.ts` and `web/sdk/src/clouds.ts` (what token each cloud
//! takes, decision 0171) to it; `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` rewrites them.
//!
//! Three tables: `ROUTES`, only what a request needs (method, path, and the names of the inputs its path does not
//! hold, since each `{name}` in a path is an input that is always given), which the SDK's client reads and so every
//! page carries, for every operation a browser's session may be allowed; `OPERATOR_ROUTES`, the same for what only
//! the operator's token may do, which no session ever is, and `TOKEN_ROUTES`, for what hands out a secret no session is
//! given (`secrets::HANDS_OUT`), so no page sends either: a module of its own, since a bundler
//! keeps a module's used exports together, and the activity log reads it (lazily) to word what a token did; and
//! `OPERATIONS`, with every summary, for what describes operations (to a person or a browser agent), which stays out
//! of a page that does not.

use std::fmt::Write as _;

use weft_domain::CloudKind;

use crate::OPERATIONS;
use crate::operations::{Guard, Input, Operation};

/// `web/sdk/src/operations.ts`, as the contract says it should be.
pub fn typescript() -> String {
    let mut out = String::from(
        "// Generated from weft_contracts::OPERATIONS: do not edit. After changing an operation, run\n\
         // `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).\n\n\
         export type Method = \"GET\" | \"POST\" | \"PUT\" | \"DELETE\";\n\n\
         export interface InputSpec {\n  readonly name: string;\n  readonly summary: string;\n  \
         readonly required: boolean;\n  readonly flag: boolean;\n}\n\n\
         export interface OperationSpec {\n  readonly id: OperationId;\n  readonly method: Method;\n  \
         readonly path: string;\n  readonly summary: string;\n  readonly inputs: readonly InputSpec[];\n}\n\n",
    );
    out.push_str(
        "/** What each operation takes: a path placeholder, a body field, or a query parameter. */\n",
    );
    out.push_str("export interface Inputs {\n");
    for op in OPERATIONS {
        let _ = writeln!(out, "  {}: {};", quoted(op.id), input_type(op.inputs));
    }
    out.push_str("}\n\nexport type OperationId = keyof Inputs;\n\n");
    let operator: Vec<String> =
        OPERATIONS.iter().filter(|op| operator_only(op)).map(|op| quoted(op.id)).collect();
    out.push_str("/** What only the operator's token may do: no browser's session is ever allowed it. */\n");
    let _ = writeln!(out, "export type OperatorOperationId = {};\n", operator.join(" | "));
    let token: Vec<String> = OPERATIONS.iter().filter(|op| token_only(op)).map(|op| quoted(op.id)).collect();
    out.push_str("/** What hands out a secret no browser's session is given: a token's alone. */\n");
    let _ = writeln!(out, "export type TokenOperationId = {};\n", token.join(" | "));
    out.push_str("/** What a browser's session may be allowed, as a member of a team. */\n");
    out.push_str(
        "export type SessionOperationId = Exclude<OperationId, OperatorOperationId | TokenOperationId>;\n\n",
    );
    out.push_str(
        "/** What a request needs: method, path, and the names of the inputs not in its path, `?` after one that may be \
         left out. */\n",
    );
    out.push_str(
        "export const ROUTES: { readonly [Id in SessionOperationId]: readonly [Method, string, ...string[]] } = {\n",
    );
    for op in OPERATIONS.iter().filter(|op| !operator_only(op) && !token_only(op)) {
        out.push_str(&route(op));
    }
    out.push_str("};\n\n");
    out.push_str("export const OPERATIONS: { readonly [Id in OperationId]: OperationSpec } = {\n");
    for op in OPERATIONS {
        out.push_str(&spec(op));
    }
    out.push_str("};\n");
    out
}

/// `web/sdk/src/operator-routes.ts`: the routes of what only the operator's token may do, and of what hands a token
/// a secret no session is given, which no page sends.
pub fn operator_routes_typescript() -> String {
    let mut out = String::from(
        "// Generated from weft_contracts::OPERATIONS: do not edit. After changing an operation, run\n\
         // `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).\n\n\
         import type { Method, OperatorOperationId, TokenOperationId } from \"./operations.ts\";\n\n\
         /** The routes of what only the operator's token may do: no browser's session is ever allowed it, so no page \
         sends it. */\n\
         export const OPERATOR_ROUTES: { readonly [Id in OperatorOperationId]: readonly [Method, string, ...string[]] } = {\n",
    );
    for op in OPERATIONS.iter().filter(|op| operator_only(op)) {
        out.push_str(&route(op));
    }
    out.push_str(
        "};\n\n/** The routes of what hands out a secret no browser's session is given, so no page sends it. */\n\
         export const TOKEN_ROUTES: { readonly [Id in TokenOperationId]: readonly [Method, string, ...string[]] } = {\n",
    );
    for op in OPERATIONS.iter().filter(|op| token_only(op)) {
        out.push_str(&route(op));
    }
    out.push_str("};\n");
    out
}

fn input_type(inputs: &[Input]) -> String {
    if inputs.is_empty() {
        return "Record<string, never>".to_owned();
    }
    let fields: Vec<String> = inputs
        .iter()
        .map(|input| {
            let optional = if input.required { "" } else { "?" };
            let kind = if input.flag { "boolean" } else { "string" };
            format!("{}{optional}: {kind}", input.name)
        })
        .collect();
    format!("{{ {} }}", fields.join("; "))
}

/// Whether only the operator's token may do `op`: a browser's session never is the operator.
fn operator_only(op: &Operation) -> bool {
    op.guard == Guard::Operator
}

/// Whether `op` hands out a secret no browser's session is given (`secrets::HANDS_OUT`).
fn token_only(op: &Operation) -> bool {
    crate::secrets::refused_to_a_session(op.id).is_some()
}

/// Whether `input` is one of `op`'s path placeholders.
fn in_path(op: &Operation, input: &Input) -> bool {
    op.path.contains(&format!("{{{}}}", input.name))
}

/// One operation's route on one line: `"logs.get": ["GET", "/v1/projects/{name}/logs", "after?"],`.
fn route(op: &Operation) -> String {
    let mut parts = vec![quoted(op.method.as_str()), quoted(op.path)];
    parts.extend(op.inputs.iter().filter(|input| !in_path(op, input)).map(|input| {
        let optional = if input.required { "" } else { "?" };
        quoted(&format!("{}{optional}", input.name))
    }));
    format!("  {}: [{}],\n", quoted(op.id), parts.join(", "))
}

/// One operation on one line, so the file stays one line per operation however many there are.
fn spec(op: &Operation) -> String {
    let inputs: Vec<String> = op
        .inputs
        .iter()
        .map(|input| {
            format!(
                "{{ name: {}, summary: {}, required: {}, flag: {} }}",
                quoted(input.name),
                quoted(input.summary),
                input.required,
                input.flag
            )
        })
        .collect();
    format!(
        "  {id}: {{ id: {id}, method: {method}, path: {path}, summary: {summary}, inputs: [{inputs}] }},\n",
        id = quoted(op.id),
        method = quoted(op.method.as_str()),
        path = quoted(op.path),
        summary = quoted(op.summary),
        inputs = inputs.join(", "),
    )
}

/// `web/sdk/src/clouds.ts`: the token each provider's account takes, the narrowest it allows (decision 0171), for
/// the form that asks for one, as `weft clouds connect` and the guide say it.
pub fn clouds_typescript() -> String {
    let mut out = String::from(
        "// Generated from weft_domain::CloudKind: do not edit. After changing what a token needs, run\n\
         // `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).\n\n\
         /** The token to give Weft for each provider's account: the narrowest that provider allows. */\n\
         export const TOKEN_NEEDS = {\n",
    );
    for kind in CloudKind::ALL {
        let _ = writeln!(out, "  {}: {},", kind.as_str(), quoted(kind.token_needs()));
    }
    out.push_str("} as const;\n");
    out
}

/// A TypeScript string literal: JSON's escaping is TypeScript's.
fn quoted(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_sdk_has_every_operation_of_the_contract() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/sdk/src/");
        for (file, wanted) in [
            ("operations.ts", typescript()),
            ("operator-routes.ts", operator_routes_typescript()),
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
        assert!(
            ts.contains(r#""logs.get": ["GET", "/v1/projects/{name}/logs", "after?", "lines?"],"#),
            "{ts}"
        );
        assert!(ts.contains(r#""env.set": ["PUT", "/v1/projects/{name}/env/{key}", "value", "#), "{ts}");
        assert!(
            ts.contains(r#""projects.list": ["GET", "/v1/projects"],"#),
            "an operation that takes nothing"
        );
        let routes =
            ts.split("export const ROUTES").nth(1).and_then(|t| t.split("};").next()).unwrap_or_default();
        assert!(!routes.contains("summary"), "no summaries in what every page carries");
    }

    #[test]
    fn a_page_carries_no_route_no_session_may_take() {
        let (ours, operators) = (typescript(), operator_routes_typescript());
        let routes =
            ours.split("export const ROUTES:").nth(1).and_then(|t| t.split("};").next()).unwrap_or_default();
        for op in OPERATIONS {
            let line = format!("  {}: [", quoted(op.id));
            if operator_only(op) || token_only(op) {
                assert!(operators.contains(&line) && !routes.contains(&line), "{} is no session's", op.id);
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
}
