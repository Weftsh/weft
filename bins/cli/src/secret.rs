//! Secrets the CLI passes on (a Vercel or cloud token, a one-time SSH password): from an environment variable, or
//! piped in, never from a flag, where shell history would keep them.

use std::io::BufRead;

use weft_contracts::{ApiError, ErrorCode};

/// `variable`'s value, or the first line piped in, trimmed; `what` names it in the error when there is neither.
pub(crate) fn read(
    env: &impl Fn(&str) -> Option<String>,
    variable: &str,
    input: &mut dyn BufRead,
    what: &str,
) -> Result<String, ApiError> {
    first(env, variable, input, what, str::trim)
}

/// A password: `variable`'s value, or the first line piped in as it was typed, only its line ending taken off.
pub(crate) fn password(
    env: &impl Fn(&str) -> Option<String>,
    variable: &str,
    input: &mut dyn BufRead,
    what: &str,
) -> Result<String, ApiError> {
    first(env, variable, input, what, |line| line.trim_end_matches(['\n', '\r']))
}

fn first(
    env: &impl Fn(&str) -> Option<String>,
    variable: &str,
    input: &mut dyn BufRead,
    what: &str,
    keep: fn(&str) -> &str,
) -> Result<String, ApiError> {
    let secret = match env(variable).filter(|t| !t.is_empty()) {
        Some(secret) => secret,
        None => {
            let mut line = String::new();
            input.read_line(&mut line).map_err(|e| ApiError::new(ErrorCode::InvalidInput, e.to_string()))?;
            keep(&line).to_owned()
        }
    };
    if secret.is_empty() {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            format!("no {what}: set {variable}, or pipe it in (never on the command line)"),
        ));
    }
    Ok(secret)
}
