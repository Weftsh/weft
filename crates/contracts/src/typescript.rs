//! The contract as TypeScript, for `web/sdk` (decision 0042): every operation's method, path and inputs, and the
//! type of what each takes, so the dashboard can call only what the API, CLI and MCP also offer. A test holds
//! `web/sdk/src/operations.ts` to it; `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` rewrites it.
//!
//! Two tables: `ROUTES`, only what a request needs (method, path, and the names of the inputs its path does not
//! hold, since each `{name}` in a path is an input that is always given), which the SDK's client reads and so every
//! page carries; and `OPERATIONS`, with every summary, for what describes operations (to a person or a browser
//! agent), which stays out of a page that does not.

use std::fmt::Write as _;

use crate::OPERATIONS;
use crate::operations::{Input, Operation};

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
    out.push_str(
        "/** What a request needs: method, path, and the names of the inputs not in its path, `?` after one that may be \
         left out. */\n",
    );
    out.push_str(
        "export const ROUTES: { readonly [Id in OperationId]: readonly [Method, string, ...string[]] } = {\n",
    );
    for op in OPERATIONS {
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

/// A TypeScript string literal: JSON's escaping is TypeScript's.
fn quoted(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_sdk_has_every_operation_of_the_contract() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/sdk/src/operations.ts");
        let wanted = typescript();
        if std::env::var_os("WEFT_WRITE").is_some() {
            std::fs::write(path, &wanted).unwrap();
        }
        let found = std::fs::read_to_string(path).unwrap_or_default();
        assert!(
            found == wanted,
            "web/sdk/src/operations.ts is not the contract's: run `WEFT_WRITE=1 cargo nextest run -p weft-contracts \
             typescript` and commit it"
        );
    }

    #[test]
    fn types_each_input_as_text_or_a_flag_and_marks_what_may_be_left_out() {
        let ts = typescript();
        assert!(
            ts.contains(r#""projects.create": { name: string; repo: string; root_directory?: string; production_branch?: string };"#),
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
