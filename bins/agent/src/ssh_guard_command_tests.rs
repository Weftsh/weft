//! The command on a server made of a folder, beside the real guard with stand-ins for its programs, or beside a report
//! as some service left it.

use std::sync::atomic::{AtomicBool, Ordering};

use weft_testkit::TempDir;

use super::super::journal::tests::{JOURNALCTL, script};
use super::super::tests::{NFT, SSHD, TWO_PORTS};
use super::*;
use crate::ssh_guard::Guard;

const ON: &str = "on: root chose that (/etc/weft/ssh-guard).";
const LOCKED: &str = "table inet weft_lockdown {\n}\n";

struct Server(TempDir);

impl Server {
    /// One somebody connected, whose runtime service does not run.
    fn connected() -> Self {
        let server = Self(TempDir::new("ssh-guard-command"));
        std::fs::create_dir_all(server.0.path().join("run/weft-runtime")).unwrap();
        std::fs::create_dir_all(server.0.path().join("etc/weft")).unwrap();
        server
    }

    fn at(&self, file: &str) -> std::path::PathBuf {
        self.0.path().join(file)
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.at(file), text).unwrap();
    }

    fn choice(&self) -> Option<String> {
        found(&self.at("etc/weft/ssh-guard")).unwrap()
    }

    /// Leaves a report, `ago` old.
    fn reported(&self, on: bool, blocked: u64, ago: Duration) {
        let report = GuardReport { on, blocked, written_at: SystemClock.now().minus(ago) };
        self.write("run/weft-runtime/ssh-guard.json", &serde_json::to_string(&report).unwrap());
    }

    /// Runs the command as root, which does not wait long.
    fn runs(&self, word: &str) -> Answer {
        SshGuardCommand::under(self.0.path(), Duration::from_millis(250)).answer(&[word], true)
    }

    /// The same beside a runtime service that looks all the while, and has far longer than it needs.
    fn runs_beside_the_service(&self, words: &[&str]) -> Vec<Answer> {
        let folder = self.0.path();
        for (name, body) in
            [("nft", NFT), ("sshd", SSHD), ("journalctl", JOURNALCTL), ("setpriv", r#"exec setpriv "$@""#)]
        {
            script(folder, name, body);
        }
        self.write("settings", TWO_PORTS);
        self.write("journal", "");
        let over = AtomicBool::new(false);
        std::thread::scope(|threads| {
            threads.spawn(|| {
                let mut guard = Guard::under(folder, folder);
                while !over.load(Ordering::Relaxed) {
                    guard.look_now();
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            let command = SshGuardCommand::under(folder, Duration::from_secs(20));
            let answers = words.iter().map(|word| command.answer(&[word], true)).collect();
            over.store(true, Ordering::Relaxed);
            answers
        })
    }
}

#[test]
fn turns_the_guard_on_and_off_and_says_so_once_the_service_has_done_it() {
    let server = Server::connected();
    let on = server.runs_beside_the_service(&["on"]).remove(0);
    assert_eq!(on.code, 0, "{on:?}");
    for words in [
        "is on: 5 failed sign-ins from one address within 10 minutes shut it out of SSH for 10 minutes.",
        "signed in from in the last 7 days is never shut out",
        "To turn it off: sudo weft-ssh-guard off",
    ] {
        assert!(on.said.contains(words), "{on:?}");
    }
    assert!(server.at("chain").exists(), "the firewall's rules are loaded");
    assert_eq!(server.choice().as_deref(), Some("on\n"));
    let is = std::fs::metadata(server.at("etc/weft/ssh-guard")).unwrap();
    assert_eq!((is.mode() & 0o777, is.uid()), (0o644, rustix::process::geteuid().as_raw()));

    let off = server.runs_beside_the_service(&["off"]).remove(0);
    assert_eq!(off.code, 0, "{off:?}");
    assert!(off.said.contains("is off, and every block is gone"), "{off:?}");
    assert!(!server.at("chain").exists(), "the firewall's rules are gone");
    assert_eq!(server.choice().as_deref(), Some("off\n"));
}

/// A choice that is written again is a new one to the service, which would let go whom it blocks.
#[test]
fn the_same_word_twice_leaves_the_same_file_and_says_the_same() {
    let server = Server::connected();
    for word in ["on", "off"] {
        let first = server.runs_beside_the_service(&[word]).remove(0);
        let file = || {
            let is = std::fs::metadata(server.at("etc/weft/ssh-guard")).unwrap();
            (is.ino(), is.modified().unwrap(), server.choice())
        };
        let before = file();
        assert_eq!(server.runs_beside_the_service(&[word, word]), [first.clone(), first]);
        assert_eq!(file(), before);
    }
}

#[test]
fn a_file_that_somebody_else_could_change_is_replaced() {
    let server = Server::connected();
    server.write("etc/weft/ssh-guard", "on\n");
    std::fs::set_permissions(
        server.at("etc/weft/ssh-guard"),
        std::os::unix::fs::PermissionsExt::from_mode(0o666),
    )
    .unwrap();
    server.runs("on");
    assert_eq!(std::fs::metadata(server.at("etc/weft/ssh-guard")).unwrap().mode() & 0o777, 0o644);

    std::fs::rename(server.at("etc/weft/ssh-guard"), server.at("elsewhere")).unwrap();
    std::os::unix::fs::symlink(server.at("elsewhere"), server.at("etc/weft/ssh-guard")).unwrap();
    server.runs("on");
    assert!(std::fs::symlink_metadata(server.at("etc/weft/ssh-guard")).unwrap().is_file());
}

/// The service is stopped, or cannot do it: what an earlier look of its left behind proves nothing.
#[test]
fn says_that_the_choice_is_not_yet_at_work_where_no_new_report_says_so() {
    let server = Server::connected();
    let late = |word: &str| {
        let answer = server.runs(word);
        assert_eq!(answer.code, 1, "{answer:?}");
        assert_eq!(server.choice(), Some(format!("{word}\n")));
        let written =
            format!("The choice is written (/etc/weft/ssh-guard says {word}), but it is not yet at work");
        assert!(answer.said.starts_with(&written), "{answer:?}");
        assert!(
            answer.said.contains("did not say so within")
                && answer.said.contains("journalctl -u weft-runtime"),
            "{answer:?}"
        );
    };
    late("on");
    for word in ["on", "off", "on"] {
        // It says already what is asked, or says it of a time that is still to come.
        for ago in [Duration::ZERO, Duration::from_secs(60)] {
            server.reported(word == "on", 0, ago);
            late(word);
        }
        let ahead = GuardReport {
            on: word == "on",
            blocked: 0,
            written_at: SystemClock.now().plus(READ_EVERY * 600),
        };
        server.write("run/weft-runtime/ssh-guard.json", &serde_json::to_string(&ahead).unwrap());
        late(word);
    }
    server.write("run/weft-runtime/ssh-guard.json", "{");
    late("off");
}

#[test]
fn says_that_nothing_was_changed_where_the_choice_cannot_be_written() {
    let server = Server::connected();
    std::fs::create_dir_all(server.at("etc/weft/ssh-guard/folder")).unwrap();
    let answer = server.runs("on");
    assert_eq!(answer.code, 1, "{answer:?}");
    assert!(answer.said.starts_with("Nothing was changed: cannot write /etc/weft/ssh-guard: "), "{answer:?}");
    assert_eq!(std::fs::read_dir(server.at("etc/weft")).unwrap().count(), 1, "nothing is left beside it");
}

/// `status`, which has to end well and to change nothing.
#[track_caller]
fn status(server: &Server) -> String {
    let before = server.choice();
    let answer = server.runs("status");
    assert_eq!((answer.code, server.choice()), (0, before), "{answer:?}");
    answer.said.strip_prefix("The block on SSH guessing is set to ").unwrap().to_owned()
}

#[test]
fn status_says_who_chose_it_and_how_many_addresses_are_blocked() {
    let server = Server::connected();
    server.reported(false, 0, Duration::ZERO);
    let nobody = "Nobody chose otherwise.\n0 addresses are blocked.";
    assert_eq!(status(&server), format!("off: the default on a server somebody connected. {nobody}"));
    server.write("etc/weft/firewall.nft", LOCKED);
    server.reported(true, 0, Duration::ZERO);
    assert_eq!(status(&server), format!("on: the default on a server Weft made. {nobody}"));
    server.write("etc/weft/ssh-guard", "on\n");
    server.reported(true, 1, Duration::from_secs(240));
    assert_eq!(status(&server), format!("{ON}\n1 address is blocked."));
    server.reported(true, 12, Duration::ZERO);
    assert_eq!(status(&server), format!("{ON}\n12 addresses are blocked."));
    server.write("etc/weft/ssh-guard", "yes\n");
    server.reported(false, 0, Duration::ZERO);
    let why = "off, because /etc/weft/ssh-guard holds neither on nor off: `yes`";
    assert_eq!(status(&server), format!("{why}\n0 addresses are blocked."));
}

#[test]
fn status_says_that_the_choice_is_not_at_work_where_the_service_does_not_say_so() {
    let server = Server::connected();
    server.write("etc/weft/ssh-guard", "on\n");
    let not = "That choice is not at work: Weft's runtime service";
    let unknown = format!(
        "{ON}\nHow many addresses are blocked is not known.\n{not} has left no report within the last five \
         minutes.\n{SEE_WHY}"
    );
    assert_eq!(status(&server), unknown, "no report");
    server.reported(true, 3, Duration::from_secs(301));
    assert_eq!(status(&server), unknown, "an old one");
    server.reported(false, 0, Duration::ZERO);
    assert_eq!(
        status(&server),
        format!("{ON}\n0 addresses are blocked.\n{not} last said that it is off.\n{SEE_WHY}")
    );
}

#[test]
fn takes_three_words_from_root_alone() {
    let server = Server::connected();
    let command = SshGuardCommand::under(server.0.path(), Duration::ZERO);
    for words in [&[][..], &["On"], &["on", "off"], &["on; reboot"], &["--help"]] {
        for as_root in [true, false] {
            assert_eq!(
                command.answer(words, as_root),
                Answer { said: USAGE.to_owned(), code: 2 },
                "{words:?}"
            );
        }
    }
    for word in ["on", "off", "status"] {
        let refused = Answer { said: "run this as root, or with sudo".to_owned(), code: 1 };
        assert_eq!(command.answer(&[word], false), refused);
    }
    assert_eq!(std::fs::read_dir(server.at("etc/weft")).unwrap().count(), 0, "nothing is written");
}
