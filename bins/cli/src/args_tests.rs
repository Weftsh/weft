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

/// What the contract calls one thing and the command line another: a project by its name, a list given one at a time.
const CALLED: &[(&str, &str)] =
    &[("name", "project"), ("id", "deployment"), ("environments", "environment"), ("events", "event")];

/// Inputs no command takes as an argument, since anyone on the machine can read a command's arguments: each is read
/// from the environment or from standard input.
const NEVER_ARGUMENTS: &[(&str, &str)] = &[
    ("clouds.connect", "token"),
    ("clouds.sizes_for_token", "token"),
    ("import.vercel", "vercel_token"),
    ("marketplace.backup_config", "secret"),
    ("storage.connect", "secret_access_key"),
];

/// CLI parity goes down to each input: one the contract gives an operation and its command lacks is something the
/// dashboard and an agent can do that a person at a terminal cannot.
#[test]
fn takes_every_input_the_contract_gives_an_operation() {
    let root = Cli::command();
    for op in OPERATIONS {
        let command = command_for(&root, op.cli).unwrap();
        let takes = |name: &str| command.get_arguments().any(|arg| arg.get_id() == name);
        for input in op.inputs {
            let called = CALLED.iter().any(|(contract, here)| *contract == input.name && takes(here));
            // `--team` of an import is Vercel's: `vercel_team` beside Weft's own.
            let vendors = input.name.strip_prefix("vercel_").is_some_and(&takes);
            let never = NEVER_ARGUMENTS.contains(&(op.id, input.name));
            assert!(
                takes(input.name) || called || vendors || never,
                "`weft {}` has no `{}`",
                op.cli.join(" "),
                input.name
            );
            assert!(
                !(never && takes(input.name)),
                "`weft {}` takes a secret as an argument",
                op.cli.join(" ")
            );
        }
    }
    for (id, input) in NEVER_ARGUMENTS {
        let op = OPERATIONS.iter().find(|op| op.id == *id);
        assert!(
            op.is_some_and(|op| op.inputs.iter().any(|i| i.name == *input)),
            "{id} has no {input} any more"
        );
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

/// Asked for a cloud account's token, a person is told first which token to make, each provider's narrowest
/// (decision 0171).
#[test]
fn says_under_connects_help_what_token_each_provider_takes() {
    let root = Cli::command();
    let connect = command_for(&root, &["clouds", "connect"]).unwrap();
    let help = connect.get_after_help().map(ToString::to_string).unwrap_or_default();
    for kind in weft_domain::CloudKind::ALL {
        assert!(help.contains(&format!("{}: {}", kind.as_str(), kind.token_needs())), "{help}");
    }
}
