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

/// What the contract calls one thing and an operation's command another: a project by its name, a list given one at a
/// time. Each operation it is so of is named, as in another the same word may be something else: `weft tokens create`
/// takes a token's name and the project it reaches.
const CALLED: &[(&str, &str, &[&str])] = &[
    ("name", "project", OF_A_PROJECT),
    ("id", "deployment", &["deployments.logs", "deployments.promote"]),
    ("environments", "environment", &["env.set"]),
    ("events", "event", &["webhooks.create", "webhooks.update"]),
    ("vercel_team", "team", &["import.vercel"]),
];

const OF_A_PROJECT: &[&str] = &[
    "access.allow",
    "access.deny",
    "access.private",
    "access.protect_production",
    "access.show",
    "app_key.get",
    "app_key.rotate",
    "blobs.delete",
    "blobs.list",
    "blobs.upload",
    "blobs.url",
    "bypass.create",
    "bypass.list",
    "bypass.revoke",
    "deployments.create",
    "deployments.list",
    "deployments.logs",
    "deployments.promote",
    "domains.add",
    "domains.list",
    "domains.remove",
    "env.copy_from",
    "env.export",
    "env.list",
    "env.pull",
    "env.set",
    "env.unset",
    "firewall.allow",
    "firewall.block",
    "firewall.cloudflare",
    "firewall.limit",
    "firewall.remove",
    "firewall.show",
    "jobs.enqueue",
    "jobs.list",
    "logs.get",
    "logs.whole",
    "metrics.full",
    "metrics.get",
    "previews.remove",
    "projects.rollback",
    "runs.create",
    "runs.get",
    "share.create",
    "share_links.list",
    "share_links.revoke",
    "uploads.create",
    "uptime.get",
];

/// Inputs no command takes as an argument, since anyone on the machine can read a command's arguments: each is read
/// from the environment or from standard input. This list is kept by hand, as nothing in the contract says which inputs are secrets:
/// one that a command takes as an argument and that is not listed here is found by whoever reviews it, not by a test.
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
            let called = CALLED.iter().find(|(name, _, ops)| *name == input.name && ops.contains(&op.id));
            let never = NEVER_ARGUMENTS.contains(&(op.id, input.name));
            assert!(
                takes(called.map_or(input.name, |(_, here, _)| here)) || never,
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
    let called = CALLED.iter().flat_map(|(input, _, ops)| ops.iter().map(move |id| (*id, *input)));
    for (id, input) in NEVER_ARGUMENTS.iter().copied().chain(called) {
        let op = OPERATIONS.iter().find(|op| op.id == id);
        assert!(
            op.is_some_and(|op| op.inputs.iter().any(|i| i.name == input)),
            "{id} has no {input} any more"
        );
    }
}

#[test]
fn checks_its_own_definition() {
    Cli::command().debug_assert();
}

#[test]
fn never_shows_the_token_or_a_variable_s_value_in_debug_output() {
    let cli =
        Cli::try_parse_from(["weft", "--token", "a-token-given-as-a-flag", "projects", "list"]).unwrap();
    let shown = format!("{cli:?} {cli:#?}");
    assert!(!shown.contains("a-token-given-as-a-flag"), "{shown}");
    assert!(shown.contains("Projects"), "{shown}");
    let set = ["weft", "env", "set", "shop", "DATABASE_URL", "postgres://a:s3cret@h"];
    let shown = format!("{:?}", Cli::try_parse_from(set).unwrap());
    assert!(shown.contains("DATABASE_URL") && !shown.contains("s3cret"), "{shown}");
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

/// `weft promote --help` still said "without rebuilding" of every deployment after a preview was built again as
/// production's (decision 0248): it says what the operation's summary does.
#[test]
fn says_of_promote_what_the_contract_says_a_preview_built_again_first() {
    let root = Cli::command();
    let about = command_for(&root, &["promote"]).unwrap().get_about().map(ToString::to_string);
    let promote = OPERATIONS.iter().find(|op| op.id == "deployments.promote").unwrap();
    assert_eq!(about.as_deref(), Some(promote.summary));
    assert!(promote.summary.contains("a preview built again first, with production's variables and key"));
}
