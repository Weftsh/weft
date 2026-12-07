//! `args.rs`'s tests: every operation is a command with its flags, and the definition holds.

use clap::CommandFactory;
use weft_contracts::OPERATIONS;

use super::*;

/// CLI parity: every operation in the contract is a command.
#[test]
fn has_a_command_for_every_operation() {
    let root = Cli::command();
    for op in OPERATIONS {
        let found = command_for(&root, op.cli);
        assert!(found.is_some(), "`weft {}` is missing for {}", op.cli.join(" "), op.id);
    }
}

/// Every flag in the contract (`dry_run`) is a switch on its command (`--dry-run`), so no surface lacks it.
#[test]
fn has_every_flag_the_contract_gives_an_operation() {
    let root = Cli::command();
    for op in OPERATIONS {
        let command = command_for(&root, op.cli).unwrap();
        for input in op.inputs.iter().filter(|i| i.flag) {
            let long = input.name.replace('_', "-");
            let arg = command.get_arguments().find(|a| a.get_long() == Some(long.as_str()));
            let arg = arg.unwrap_or_else(|| panic!("`weft {}` lacks --{long}", op.cli.join(" ")));
            assert!(matches!(arg.get_action(), clap::ArgAction::SetTrue), "--{long} is not a switch");
        }
    }
}

#[test]
fn checks_its_own_definition() {
    Cli::command().debug_assert();
}

#[test]
fn never_shows_the_token_in_debug_output() {
    let cli =
        Cli::try_parse_from(["weft", "--token", "a-token-given-as-a-flag", "projects", "list"]).unwrap();
    let shown = format!("{cli:?} {cli:#?}");
    assert!(!shown.contains("a-token-given-as-a-flag"), "{shown}");
    assert!(shown.contains("Projects"), "{shown}");
}
