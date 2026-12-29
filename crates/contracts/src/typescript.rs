//! The contract as TypeScript, for `web/sdk` (decision 0042): every operation's method, path and inputs, and the
//! type of what each takes, so the dashboard can call only what the API, CLI and MCP also offer. A test holds
//! `web/sdk/src/operations.ts`, `web/sdk/src/marketplace-operations.ts`, `web/sdk/src/webhook-events.ts`,
//! `web/sdk/src/webhook-operations.ts`, `web/sdk/src/operator-routes.ts` and `web/sdk/src/clouds.ts` (what token each
//! cloud takes, decision 0171) to it; `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` rewrites them.
//!
//! Marketplace and webhook ops live in their own modules so `operations.ts` stays under the 400-line file bar
//! (decisions 0214 and 0209). The tables: `ROUTES`, only what a request needs (method, path, and the names of the
//! inputs its path does not hold), for every operation a browser's session may be allowed, which the SDK's client
//! reads and so every page carries; `OPERATOR_ROUTES`, the same for what only the operator's token may do, which no
//! session ever is, and `TOKEN_ROUTES`, for what no session may ask for (`secrets::refused_to_a_session`), so no
//! page sends either: a module of its own, since a bundler keeps a module's used exports together; and `OPERATIONS`,
//! with every summary, which stays out of a page that does not describe operations.

use std::fmt::Write as _;

use weft_domain::{CloudKind, WebhookEventType};

use crate::OPERATIONS;
use crate::operations::{Guard, Input, Operation};

/// `web/sdk/src/operations.ts`, as the contract says it should be.
pub fn typescript() -> String {
    let mut out = String::from(
        "// Generated from weft_contracts::OPERATIONS: do not edit. After changing an operation, run\n\
         // `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).\n\n\
         import {\n  MARKETPLACE_OPERATIONS,\n  MARKETPLACE_ROUTES,\n  type MarketplaceInputs,\n} from \
         \"./marketplace-operations.ts\";\n\
         import type { OperatorOperationId, TokenOperationId } from \"./operator-routes.ts\";\n\
         import {\n  WEBHOOK_OPERATIONS,\n  WEBHOOK_ROUTES,\n  type WebhookInputs,\n} from \
         \"./webhook-operations.ts\";\n\n\
         export type Method = \"GET\" | \"POST\" | \"PUT\" | \"DELETE\";\n\n\
         export interface InputSpec {\n  readonly name: string;\n  readonly summary: string;\n  \
         readonly required: boolean;\n  readonly flag: boolean;\n}\n\n\
         export interface OperationSpec {\n  readonly id: OperationId;\n  readonly method: Method;\n  \
         readonly path: string;\n  /** What it does to what it touches (`Operation::effect`): what the buttons left to a \
         person are judged by. */\n  readonly does: \"reads\" | \"links\" | \"hands_out\" | \"adds\" | \"opens\" | \
         \"overwrites\";\n  readonly summary: string;\n  readonly inputs: readonly InputSpec[];\n}\n\n",
    );
    out.push_str(
        "/** What each operation takes: a path placeholder, a body field, or a query parameter. */\n",
    );
    out.push_str("export interface Inputs extends MarketplaceInputs, WebhookInputs {\n");
    for op in OPERATIONS.iter().filter(|op| !marketplace(op) && !webhooks(op)) {
        let _ = writeln!(out, "  {}: {};", quoted(op.id), input_type(op.inputs));
    }
    out.push_str("}\n\nexport type OperationId = keyof Inputs;\n\n");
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
    let sent = |op: &&Operation| !operator_only(op) && !token_only(op) && !marketplace(op) && !webhooks(op);
    for op in OPERATIONS.iter().filter(sent) {
        out.push_str(&route(op));
    }
    out.push_str("  ...MARKETPLACE_ROUTES,\n  ...WEBHOOK_ROUTES,\n};\n\n");
    out.push_str("export const OPERATIONS: { readonly [Id in OperationId]: OperationSpec } = {\n");
    for op in OPERATIONS.iter().filter(|op| !marketplace(op) && !webhooks(op)) {
        out.push_str(&spec(op));
    }
    out.push_str("  ...MARKETPLACE_OPERATIONS,\n  ...WEBHOOK_OPERATIONS,\n};\n");
    out
}

/// `web/sdk/src/marketplace-operations.ts`: marketplace Inputs, ROUTES and OPERATIONS (decision 0214).
pub fn marketplace_operations_typescript() -> String {
    let mut out = String::from(
        "// Generated from weft_contracts::OPERATIONS (marketplace.*): do not edit. After changing an operation, run\n\
         // `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).\n\n\
         import type { Method, OperationSpec } from \"./operations.ts\";\n\n",
    );
    out.push_str("/** What each marketplace operation takes. */\n");
    out.push_str("export interface MarketplaceInputs {\n");
    for op in OPERATIONS.iter().filter(|op| marketplace(op)) {
        let _ = writeln!(out, "  {}: {};", quoted(op.id), input_type(op.inputs));
    }
    out.push_str("}\n\n");
    out.push_str(
        "export const MARKETPLACE_ROUTES: {\n  readonly [Id in keyof MarketplaceInputs]: readonly [Method, string, \
         ...string[]];\n} = {\n",
    );
    for op in OPERATIONS.iter().filter(|op| marketplace(op)) {
        out.push_str(&route(op));
    }
    out.push_str("};\n\n");
    out.push_str(
        "export const MARKETPLACE_OPERATIONS: { readonly [Id in keyof MarketplaceInputs]: OperationSpec } = {\n",
    );
    for op in OPERATIONS.iter().filter(|op| marketplace(op)) {
        out.push_str(&spec(op));
    }
    out.push_str("};\n");
    out
}

/// `web/sdk/src/operator-routes.ts`: what only the operator's token may do, and what is refused to every session, with
/// their routes, which no page sends.
pub fn operator_routes_typescript() -> String {
    let mut out = String::from(
        "// Generated from weft_contracts::OPERATIONS: do not edit. After changing an operation, run\n\
         // `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).\n\n\
         import type { Method } from \"./operations.ts\";\n\n",
    );
    let ids = |of: fn(&Operation) -> bool| {
        let ids: Vec<String> = OPERATIONS.iter().filter(|op| of(op)).map(|op| quoted(op.id)).collect();
        ids.join(" | ")
    };
    out.push_str("/** What only the operator's token may do: no browser's session is ever allowed it. */\n");
    let _ = writeln!(out, "export type OperatorOperationId = {};\n", ids(operator_only));
    out.push_str("/** What is refused to every browser's session: a token's alone. */\n");
    let _ = writeln!(out, "export type TokenOperationId = {};\n", ids(token_only));
    out.push_str(
        "/** The routes of what only the operator's token may do: no browser's session is ever allowed it, so no page \
         sends it. */\n\
         export const OPERATOR_ROUTES: { readonly [Id in OperatorOperationId]: readonly [Method, string, ...string[]] } = {\n",
    );
    for op in OPERATIONS.iter().filter(|op| operator_only(op)) {
        out.push_str(&route(op));
    }
    out.push_str(
        "};\n\n/** The routes of what is refused to every browser's session, so no page sends it. */\n\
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

/// Whether `op` is refused to every browser's session (`secrets::refused_to_a_session`).
fn token_only(op: &Operation) -> bool {
    crate::secrets::refused_to_a_session(op.id).is_some()
}

/// Marketplace catalog and services (decision 0214): their own generated module so `operations.ts` stays small.
fn marketplace(op: &Operation) -> bool {
    op.id.starts_with("marketplace.")
}

/// Outbound Standard Webhooks (decision 0209): their own generated module so `operations.ts` stays small.
fn webhooks(op: &Operation) -> bool {
    op.id.starts_with("webhooks.")
}

/// `web/sdk/src/webhook-events.ts`: a file of its own, so a page that lists the events downloads no operation's words.
pub fn webhook_events_typescript() -> String {
    let mut out = String::from(
        "// Generated from weft_domain::WebhookEventType: do not edit. After changing an event, run\n\
         // `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).\n\n\
         /** The events a webhook may ask for (`WebhookEventType::OFFERED`). */\n\
         export const WEBHOOK_EVENTS = [\n",
    );
    for event in WebhookEventType::OFFERED {
        let _ = writeln!(out, "  {},", quoted(event.as_str()));
    }
    out.push_str("] as const;\n");
    out
}

/// `web/sdk/src/hands-out.ts`: the operations whose answers hold a secret, for the dashboard's test that keeps none of
/// them in a browser (decision 0263). A file of its own, which no page downloads.
pub fn hands_out_typescript() -> String {
    let mut out = String::from(
        "// Generated from weft_contracts::secrets::HANDS_OUT: do not edit. After changing it, run\n\
         // `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).\n\n\
         /** The operations that hand out a secret: a browser keeps no answer of theirs (decision 0263). */\n\
         export const HANDS_OUT = [\n",
    );
    for handed in crate::secrets::HANDS_OUT {
        let _ = writeln!(out, "  {},", quoted(handed.operation));
    }
    out.push_str("] as const;\n");
    out
}

/// `web/sdk/src/webhook-operations.ts`: webhook Inputs, ROUTES and OPERATIONS (decision 0209).
pub fn webhook_operations_typescript() -> String {
    let mut out = String::from(
        "// Generated from weft_contracts::OPERATIONS (webhooks.*): do not edit. After changing an operation, run\n\
         // `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).\n\n\
         import type { Method, OperationSpec } from \"./operations.ts\";\n\n",
    );
    out.push_str("/** What each webhook operation takes. */\n");
    out.push_str("export interface WebhookInputs {\n");
    for op in OPERATIONS.iter().filter(|op| webhooks(op)) {
        let _ = writeln!(out, "  {}: {};", quoted(op.id), input_type(op.inputs));
    }
    out.push_str("}\n\n");
    out.push_str(
        "export const WEBHOOK_ROUTES: {\n  readonly [Id in keyof WebhookInputs]: readonly [Method, string, \
         ...string[]];\n} = {\n",
    );
    for op in OPERATIONS.iter().filter(|op| webhooks(op)) {
        out.push_str(&route(op));
    }
    out.push_str("};\n\n");
    out.push_str(
        "export const WEBHOOK_OPERATIONS: { readonly [Id in keyof WebhookInputs]: OperationSpec } = {\n",
    );
    for op in OPERATIONS.iter().filter(|op| webhooks(op)) {
        out.push_str(&spec(op));
    }
    out.push_str("};\n");
    out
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
        "  {id}: {{ id: {id}, method: {method}, path: {path}, does: {does}, summary: {summary}, inputs: [{inputs}] }},\n",
        id = quoted(op.id),
        method = quoted(op.method.as_str()),
        path = quoted(op.path),
        does = quoted(op.effect.does.as_str()),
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
#[path = "typescript_tests.rs"]
mod tests;
