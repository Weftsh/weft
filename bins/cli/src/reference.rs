//! `weft reference`: every operation in the contract as Markdown, with its command, MCP tool, route, inputs and
//! what a token needs for it. `skills/weft/reference.md` is this output, held to it by a test, and weft.sh
//! serves it beside `llms.txt`, so the docs agents read cannot drift from what the API does.

use std::fmt::Write as _;

use weft_contracts::{Guard, OPERATIONS, Operation};

/// The whole reference.
pub(crate) fn markdown() -> String {
    let mut out = String::from(
        "# Weft reference: every command and MCP tool\n\n\
         Generated from the contract by `weft reference`; do not edit. Every operation is one HTTP route, one \
         `weft` command and one MCP tool (`weft mcp`), so what one can do, the others can. Add `--json` to any \
         command for machine-readable output. Exit codes: 0 done, 2 the command was mistyped, 3 an input was \
         refused, 4 the token was refused or does not reach this, 5 no such thing, 6 it conflicts with what is \
         there, 7 the control plane is unreachable, 8 it needs the team's plan (`weft billing checkout`). A write \
         may carry an idempotency key (`--idempotency-key`, MCP `idempotency_key`, header `Idempotency-Key`): \
         sent again, it happens once.\n",
    );
    for op in OPERATIONS {
        operation(&mut out, op);
    }
    on_this_machine(&mut out);
    out
}

/// The commands that are no operation of the API: they run here (signing in, linking a folder, `weft dev`).
fn on_this_machine(out: &mut String) {
    out.push_str("\n## On this machine only\n\nThese run where `weft` runs and are no API operation, so no MCP tool:\n\n");
    let cli = <crate::Cli as clap::CommandFactory>::command();
    for command in cli.get_subcommands() {
        let name = command.get_name();
        if OPERATIONS.iter().any(|op| op.cli.first() == Some(&name)) || name == "help" {
            continue;
        }
        let about = command.get_about().map(ToString::to_string).unwrap_or_default();
        let _ = writeln!(out, "- `weft {name}`: {about}");
    }
}

fn operation(out: &mut String, op: &Operation) {
    let _ = write!(
        out,
        "\n## `weft {}`\n\n{}.\n\n- HTTP: `{} {}`\n- MCP tool: `{}`\n- Token: {}\n",
        op.cli.join(" "),
        op.summary,
        op.method.as_str(),
        op.path,
        op.mcp_tool,
        needs(op.guard)
    );
    if op.inputs.is_empty() {
        return;
    }
    out.push_str("\n| Input | | What it is |\n| --- | --- | --- |\n");
    for input in op.inputs {
        let kind = match (input.flag, input.required) {
            (true, _) => "flag",
            (false, true) => "required",
            (false, false) => "optional",
        };
        let _ = writeln!(out, "| `{}` | {kind} | {} |", input.name, input.summary.replace('|', "\\|"));
    }
}

/// What a token needs, in a reader's words (decision 0030).
const fn needs(guard: Guard) -> &'static str {
    match guard {
        Guard::Anyone => "any",
        Guard::Team => "a person's or the operator's; never an agent token",
        Guard::Operator => {
            "the operator's own, the control plane's `WEFT_TOKEN`; never a person's or an agent's"
        }
        Guard::Read | Guard::Upload => {
            "any that reaches the project, an agent token for its previews included"
        }
        Guard::Production => "one that reaches the project's production",
        Guard::Branch => "one that reaches the project; production's for the production branch",
        Guard::Environments => "one that reaches the project; production's when it sets production",
        Guard::Environment => "one that reaches the project; production's for production's values",
        Guard::BypassScope => "one that reaches the project; production's for a token that opens production",
        Guard::Run => "one that reaches the project; production's unless the deployment named is a preview",
        Guard::Jobs | Guard::Blobs => {
            "one that reaches the project's production, or its production app's own key (`WEFT_TOKEN`)"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEPT: &str = include_str!("../../../skills/weft/reference.md");

    /// The reference beside the skill is this command's output. When an operation changes, run
    /// `cargo run -p weft-cli -- reference > skills/weft/reference.md`.
    #[test]
    fn the_reference_beside_the_skill_is_what_the_contract_says() {
        assert!(
            KEPT == markdown(),
            "skills/weft/reference.md is stale: run `cargo run -p weft-cli -- reference > skills/weft/reference.md`"
        );
    }

    #[test]
    fn names_every_operation_with_its_command_tool_and_route() {
        let reference = markdown();
        for op in OPERATIONS {
            for part in
                [format!("## `weft {}`", op.cli.join(" ")), format!("`{}`", op.mcp_tool), op.path.to_owned()]
            {
                assert!(reference.contains(&part), "{} lacks {part}", op.id);
            }
        }
    }
}
