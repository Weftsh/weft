//! What the step says of an app its agent did not go on waiting for.

use super::*;

/// Both ids once went to `kill` as one, which could not parse them, and nothing said why there were two (CI run
/// 52365254393).
#[test]
fn an_app_started_again_is_told_with_what_the_agent_said_of_each_port() {
    crate::said::heard();
    let itself = std::process::id();
    assert_eq!(started_once_and_runs(&format!("{itself} 23193\n")), Ok(()));

    tracing::warn!(target: "weft_agent::starting", port = 23_193, "another program listens on an app's port");
    let why = started_once_and_runs(&format!("{itself} 23193\n{itself} 24222\n")).unwrap_err();
    let first = format!("process {itself} on port 23193, of which the agent said [\"message=another program");
    assert!(why.starts_with(&format!("it was started 2 times: {first}")), "{why}");
    assert!(why.ends_with(&format!("process {itself} on port 24222, of which the agent said []")), "{why}");
}

#[test]
fn an_app_that_ended_is_told_with_what_the_agent_said_of_its_port() {
    crate::said::heard();
    let mut ended = std::process::Command::new("true").spawn().unwrap();
    ended.wait().unwrap();
    let late = "the web process did not listen on its PORT (23193) within 60s";
    tracing::error!(target: "weft_agent::held", reason = late, "an app here is not run as its route says");
    let why = started_once_and_runs(&format!("{} 23193\n", ended.id())).unwrap_err();
    assert!(why.starts_with("it was started once and ended: "), "{why}");
    assert!(why.contains(late), "{why}");
}
