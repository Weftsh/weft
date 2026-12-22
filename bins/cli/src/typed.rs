//! What is typed after `weft env`, any of which may be a variable's value: a value is taken whatever it starts with
//! (`-----BEGIN ...`, `--max-old-space-size=4096`), and no error says back what was typed there, as a
//! terminal, and a CI log, keep what an error prints (decision 0006).

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{CommandFactory, Parser};
use weft_contracts::{ApiError, ErrorCode};
use weft_domain::{EnvError, EnvName};

use crate::{Cli, Command, EnvCommand, command_for};

/// The command line, or why it is none, saying nothing back that may be a value.
pub(crate) fn command_line(argv: &[String]) -> Result<Cli, clap::Error> {
    let cli = match Cli::try_parse_from(argv) {
        Ok(cli) => cli,
        Err(error) if argv.iter().any(|word| word == "env") => return Err(unsaid(error)),
        Err(error) => return Err(error),
    };
    let after_a_double_dash = argv.iter().any(|word| word == "--");
    if let Command::Env(EnvCommand::Set { value: Some(value), .. }) = &cli.command
        && !after_a_double_dash
        && let Some(flag) = misspelt(&value.0)
    {
        return Err(Cli::command().error(
            ErrorKind::UnknownArgument,
            format!(
                "a flag looks misspelt, so nothing was set: did you mean `--{flag}`? If it is the value itself, put \
                 `--` before it"
            ),
        ));
    }
    Ok(cli)
}

/// A variable's name, refused here when it cannot be one: the word may be the value, its name left out, and the API
/// would be asked for it by its address and say it back.
pub(crate) fn name(key: &str) -> Result<(), ApiError> {
    match EnvName::parse(key) {
        Err(EnvError::InvalidName(_)) => Err(ApiError::new(
            ErrorCode::InvalidInput,
            "the word after the project is no variable name: use letters, digits and `_`, not starting with a digit, \
             as in `weft env set shop DATABASE_URL <value>`. Nothing was set",
        )),
        _ => Ok(()),
    }
}

/// `error` with every word it repeats from the command line left out.
fn unsaid(mut error: clap::Error) -> clap::Error {
    let left_out = || ContextValue::String("(not shown: it may be a value)".to_owned());
    // "To pass '...' as a value, use '-- ...'": the words again, and a value needs no `--` here.
    error.remove(ContextKind::Suggested);
    match error.kind() {
        ErrorKind::UnknownArgument => error.insert(ContextKind::InvalidArg, left_out()),
        ErrorKind::InvalidSubcommand => error.insert(ContextKind::InvalidSubcommand, left_out()),
        ErrorKind::TooManyValues => error.insert(ContextKind::InvalidValue, left_out()),
        _ => None,
    };
    error
}

/// The flag of `weft env set` that `value` looks a slip of (`--dry-rn`, `--enviroment=preview`): taken for the value,
/// it would be what production deploys with.
fn misspelt(value: &str) -> Option<String> {
    let typed = value.strip_prefix("--")?;
    let typed = typed.split_once('=').map_or(typed, |(name, _)| name);
    let root = Cli::command();
    let mut flags = command_for(&root, &["env", "set"])?.get_arguments().chain(root.get_arguments());
    flags.find_map(|flag| flag.get_long().filter(|flag| near(typed, flag)).map(str::to_owned))
}

/// Whether `typed` is the start of `flag`, or three quarters of the longer one stand the same from its two ends.
fn near(typed: &str, flag: &str) -> bool {
    let longer = typed.len().max(flag.len());
    let start = typed.bytes().zip(flag.bytes()).take_while(|(a, b)| a == b).count();
    let end = typed.bytes().rev().zip(flag.bytes().rev()).take_while(|(a, b)| a == b).count();
    (typed.len() > 2 && flag.starts_with(typed)) || (start + end).min(longer) * 4 >= longer * 3
}

#[cfg(test)]
#[path = "typed_tests.rs"]
mod tests;
