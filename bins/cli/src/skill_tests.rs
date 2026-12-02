//! `skills/weft/SKILL.md` tells coding agents how to use Weft: every command it shows must parse with this
//! CLI, and every MCP tool it names must be one `weft mcp` serves, so the skill cannot go stale quietly.

use clap::Parser;
use weft_contracts::OPERATIONS;

use crate::Cli;

const SKILL: &str = include_str!("../../../skills/weft/SKILL.md");

/// Every `weft …` written in backticks.
fn commands() -> Vec<&'static str> {
    SKILL.split('`').skip(1).step_by(2).filter(|quoted| quoted.starts_with("weft ")).collect()
}

#[test]
fn shows_only_commands_this_cli_takes() {
    let shown = commands();
    assert!(shown.len() > 10, "{shown:?}");
    for command in shown {
        let words = command.split_whitespace().map(|word| match word {
            // A placeholder stands for what the agent fills in.
            "<id>" => "rev_123",
            "<value>" => "https://api.example.com",
            other => other,
        });
        if let Err(error) = Cli::try_parse_from(words) {
            panic!("`{command}` does not parse: {error}");
        }
    }
}

/// The tools named after "MCP": one, or a list of them separated by commas.
fn tools() -> Vec<&'static str> {
    let mut named = Vec::new();
    // Wherever the lines break: "MCP" then a backticked name, after any spaces or a newline.
    let after_mcp = SKILL.split("MCP").skip(1).filter_map(|rest| rest.trim_start().strip_prefix('`'));
    for mut rest in after_mcp {
        while let Some((tool, after)) = rest.split_once('`') {
            named.push(tool);
            match after.trim_start().strip_prefix(',').map(str::trim_start) {
                Some(next) if next.starts_with('`') => rest = next.trim_start_matches('`'),
                _ => break,
            }
        }
    }
    named
}

#[test]
fn names_only_tools_weft_mcp_serves() {
    let named = tools();
    assert!(named.len() > 10, "{named:?}");
    assert!(named.contains(&"get_logs"), "a name after a line break is read too: {named:?}");
    for tool in named {
        assert!(OPERATIONS.iter().any(|op| op.mcp_tool == tool), "no MCP tool `{tool}`");
    }
}
