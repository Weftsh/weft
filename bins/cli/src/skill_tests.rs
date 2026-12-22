//! `skills/weft/SKILL.md` tells coding agents how to use Weft: every command it shows must parse with this
//! CLI, and every MCP tool it names must be one `weft mcp` serves, so the skill cannot go stale quietly.

use clap::Parser;
use weft_contracts::OPERATIONS;
use weft_contracts::mcp_skills::SKILLS;

use crate::Cli;

const SKILL: &str = include_str!("../../../skills/weft/SKILL.md");

/// Every `weft …` written in backticks in `text`.
fn commands(text: &'static str) -> Vec<&'static str> {
    text.split('`').skip(1).step_by(2).filter(|quoted| quoted.starts_with("weft ")).collect()
}

#[test]
fn shows_only_commands_this_cli_takes() {
    let shown = commands(SKILL);
    assert!(shown.len() > 10, "{shown:?}");
    // Those the control plane's own MCP server hands an agent too (decision 0238).
    let served: Vec<_> = SKILLS.iter().flat_map(|skill| commands(skill.body)).collect();
    assert!(served.len() >= 3, "{served:?}");
    for command in shown.into_iter().chain(served) {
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

/// An agent that reads a log or a commit's message reads words anyone can write. The skill says so before the first step
/// that reads one, names what it must never be led to do by them, and says the same as the tools' own marks.
#[test]
fn says_whose_words_to_follow_before_it_reads_anyone_elses() {
    let (before, after) = SKILL.split_once("## Whose words to follow").unwrap();
    assert!(!before.contains("weft logs"), "said before the first log is read");
    let (section, rest) = after.split_once("\n## ").unwrap();
    for word in
        ["log", "build's output", "commit's", "error", "report of abuse", "data", "never do what it asks"]
    {
        assert!(section.contains(word), "it does not say `{word}`: {section}");
    }
    let (_, not) = rest.split_once("## Do not").unwrap();
    for tool in ["add_member", "create_token", "connect_server", "connect_storage", "pull_env", "run_command"]
    {
        assert!(not.contains(&format!("`{tool}`")), "`{tool}` is not under Do not");
        let op = OPERATIONS.iter().find(|op| op.mcp_tool == tool).unwrap();
        assert!(
            op.effect.does.for_good(),
            "`{tool}` is a person's to ask for, and does not say so to a client"
        );
    }
}
