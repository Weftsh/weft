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
