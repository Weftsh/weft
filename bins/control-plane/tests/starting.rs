//! What the control plane says first as it starts. The real binary, started as systemd starts it.
#![cfg(test)]

use std::process::Command;

/// One that a setting stops says it too: which build refused to start is what its operator asks first.
#[test]
fn says_which_release_it_is_before_anything_else() {
    let refused = Command::new(env!("CARGO_BIN_EXE_weft-control-plane"))
        .env_clear()
        .env("WEFT_LISTEN", "nowhere")
        .output()
        .unwrap();
    let said = String::from_utf8(refused.stderr).unwrap();
    assert!(!refused.status.success(), "{said}");
    let first = said.lines().next().unwrap_or_default();
    assert_eq!(first, format!("weft control plane {} is starting", weft_contracts::release()), "{said}");
}

/// Webhooks, uptime checks and custom domains go by the file alone, so one that holds no authority is no setting to
/// serve with. What it was named for is said before that, and which file it was.
#[test]
fn a_file_of_authorities_that_holds_none_is_named_and_stops_the_start() {
    let refused = Command::new(env!("CARGO_BIN_EXE_weft-control-plane"))
        .env_clear()
        .env("WEFT_TOKEN", "0123456789abcdef0123456789abcdef")
        .env("WEFT_LISTEN", "127.0.0.1:0")
        .env("SSL_CERT_FILE", "/nowhere/at/all.pem")
        .output()
        .unwrap();
    let said = String::from_utf8(refused.stderr).unwrap();
    assert!(!refused.status.success(), "{said}");
    let told = said.lines().find(|line| line.starts_with("SSL_CERT_FILE names /nowhere/at/all.pem: "));
    let told = told.unwrap_or_else(|| panic!("not a line about the file: {said}"));
    for says in ["where Mozilla's authorities refuse", "against that file alone", "webhooks, uptime checks"] {
        assert!(told.contains(says), "{told}");
    }
}
