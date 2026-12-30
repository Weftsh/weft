//! What the control plane says first as it starts. The real binary, started as systemd starts it.
#![cfg(test)]

use std::io::Write;
use std::process::{Command, Stdio};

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

/// `digest-password` with nothing set, as an operator runs it before there is any setting: how it ended, what it printed
/// and what it said.
fn digest_password(args: &[&str], input: &str) -> (bool, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_weft-control-plane"))
        .env_clear()
        .arg("digest-password")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // One that refuses its argument ends without reading, and may have closed this by now.
    child.stdin.take().unwrap().write_all(input.as_bytes()).ok();
    let ended = child.wait_with_output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (ended.status.success(), text(ended.stdout), text(ended.stderr))
}

/// Starts it with the reviewer's settings and an address it cannot listen on, so that it always ends: what it said.
fn started_with(email: &str, digest: &str) -> String {
    let ended = Command::new(env!("CARGO_BIN_EXE_weft-control-plane"))
        .env_clear()
        .env("WEFT_TOKEN", "0123456789abcdef0123456789abcdef")
        .env("WEFT_LISTEN", "192.0.2.1:1")
        .env("WEFT_DEMO_REVIEWER_EMAIL", email)
        .env("WEFT_DEMO_REVIEWER_DIGEST", digest)
        .output()
        .unwrap();
    assert!(!ended.status.success());
    String::from_utf8(ended.stderr).unwrap()
}

#[test]
fn prints_the_digest_of_a_password_alone_and_starts_with_it() {
    let password = "a password of the reviewer's";
    let made: Vec<String> = (0..2)
        .map(|_| {
            let (ended_well, printed, said) = digest_password(&[], &format!("{password}\n"));
            assert!(ended_well && said.is_empty(), "{said}");
            assert!(printed.starts_with("$argon2id$v=19$") && printed.lines().count() == 1, "{printed}");
            printed.trim_end().to_owned()
        })
        .collect();
    assert_ne!(made[0], made[1], "the same salt twice");

    let said = started_with("reviewer@example.com", &made[0]);
    assert!(said.contains("are kept in memory"), "stopped by its settings: {said}");
    assert!(!said.contains("reviewer@example.com") && !said.contains(&made[0]), "{said}");
}

#[test]
fn prints_no_digest_of_a_weak_password_or_of_one_other_programs_could_read() {
    for (args, input, why) in [
        (&[][..], "fifteen letters\n", "fewer than 16 characters"),
        (&[], &format!("{}\n", "x".repeat(257)), "more than 256 bytes"),
        (&["a password of the reviewer's"], "", "takes nothing else"),
    ] {
        let (ended_well, printed, said) = digest_password(args, input);
        assert!(!ended_well && printed.is_empty(), "{printed}");
        assert!(said.contains(why), "{said}");
        assert!(!said.contains(args.first().copied().unwrap_or(input.trim_end())), "{said}");
    }
}

#[test]
fn a_reviewers_password_in_place_of_its_digest_stops_the_start_and_is_not_repeated() {
    let said = started_with("reviewer@example.com", "a password of the reviewer's");
    assert!(said.contains("WEFT_DEMO_REVIEWER_DIGEST is not an Argon2id digest"), "{said}");
    assert!(
        !said.contains("a password of the reviewer's") && !said.contains("reviewer@example.com"),
        "{said}"
    );
}
