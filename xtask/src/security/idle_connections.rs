//! A client that keeps a connection for its next call may write that call on it just as the other side closes it: the
//! call fails with "Connection reset by peer", and nobody knows whether what it asked was done (#2234). `ureq` keeps one
//! for 15 seconds unless told otherwise. So a client says that it keeps none, or for how long. One of `weft_reach::Trust`
//! keeps none by itself; this asks the files that `one_client.rs` lets make their own.
//!
//! A builder says it in the calls on it, before it is built or its expression is over. One changed in a later statement
//! (`config = config.max_idle_age(…);`) is refused: what is said far from where a client is made is not seen there.

use std::path::Path;

use super::one_client::{LISTED, Made, Tokens, is_word, made, shipped};

const SAY: &str = "`.max_idle_connections(0)`, which keeps none, or `.max_idle_age(…)`, for less long than the other \
                   side keeps one";

pub(super) fn shape(root: &Path) -> Vec<String> {
    let files = LISTED.iter().flat_map(|(_, files)| *files);
    // One that is gone, `one_client.rs` takes off its list.
    files
        .filter_map(|file| Some(judge(file, &std::fs::read_to_string(root.join(file)).ok()?)))
        .flatten()
        .collect()
}

fn judge(file: &str, text: &str) -> Vec<String> {
    let code = shipped(text);
    let tokens = Tokens::of(&code);
    let refused = |Made { line, how, next }: Made| {
        let what_to_write = match how.as_str() {
            "ureq::Agent::config_builder" | "ureq::config::Config::builder" if says(&tokens, next) => {
                return None;
            }
            "ureq::Agent::config_builder" | "ureq::config::Config::builder" => {
                format!("say {SAY}, in the calls on it and before its `.build()`")
            }
            // What these are given comes from a builder, which is looked at.
            "ureq::Agent::new_with_config"
            | "ureq::Agent::with_parts"
            | "ureq::Agent::from"
            | ".new_agent()" => {
                return None;
            }
            _ => format!("it cannot say so: make it with `ureq::Agent::config_builder()` and say {SAY}"),
        };
        Some(format!(
            "{file}:{line}: `{how}` makes an HTTP client that may keep its connection for the next call and does not say \
             for how long, so that call can fail as the other side closes it: {what_to_write}"
        ))
    };
    made(&tokens).into_iter().filter_map(refused).collect()
}

/// Whether the builder whose path ends before `at` is told what to keep: of the calls on it, and on what it is handed to
/// (`configured(Config::builder(), within).max_idle_connections(0)`), the last word on each counts.
fn says(tokens: &Tokens, mut at: usize) -> bool {
    let (mut none, mut age) = (false, false);
    loop {
        match tokens.at(at) {
            "(" => at = closed(tokens, at + 1) + 1,
            // The end of what it stands in, which has calls of its own.
            ")" | "?" => at += 1,
            // What stands beside it is another's.
            "," => at = closed(tokens, at),
            // From here on it is settled: a `max_idle_age()` on what was built only reads it.
            "." if tokens.at(at + 1) == "build" => break,
            "." if tokens.at(at + 1).starts_with(is_word) => {
                let given = (tokens.at(at + 2) == "(").then(|| tokens.at(at + 3));
                match (tokens.at(at + 1), given) {
                    ("max_idle_connections", Some(most)) => none = most == "0" && tokens.at(at + 4) == ")",
                    ("max_idle_age", Some(_)) => age = true,
                    _ => {}
                }
                at += 2;
            }
            _ => break,
        }
    }
    none || age
}

/// Where the bracket closes that is open at `at`.
fn closed(tokens: &Tokens, mut at: usize) -> usize {
    let mut open = 0;
    loop {
        match tokens.at(at) {
            "(" | "[" | "{" => open += 1,
            ")" | "]" | "}" if open > 0 => open -= 1,
            ")" | "]" | "}" | "" => return at,
            _ => {}
        }
        at += 1;
    }
}

#[cfg(test)]
#[path = "idle_connections_tests.rs"]
mod tests;
