//! The SSH guard against stand-ins for `nft`, `sshd` and `journalctl` that write down how they were called. What the rules do to real
//! packets is tried in `crates/adapters/runc/src/ssh_guard_tests.rs`, as root in a network namespace.

use std::os::unix::fs::PermissionsExt;

use serde_json::Value;
use weft_domain::LOCKDOWN_TABLE;
use weft_testkit::{TempDir, TracedEvent, traced};

use super::journal::tests::{JOURNALCTL, SSHD as BY_SSHD, at, failure, log, reader, script};
use super::*;

#[path = "ssh_guard_blocking_tests.rs"]
mod blocking;

/// Answers `sshd -T` with the file `settings`, and like sshd not at all without its folder.
pub(super) const SSHD: &str = r#"echo "sshd $*" >> "$at/calls"
if [ ! -d "$at/run/sshd" ]; then echo "Missing privilege separation directory: $at/run/sshd" >&2; exit 255; fi
cat "$at/settings""#;

/// A table is the file `chain` with its rules and the file `set` with its addresses and how long each is blocked, which
/// loading rules leaves alone. As nft does, it adds no address that is there, takes out none that is not, and refuses to
/// take one out in the run that empties its set (Linux 6.18, of an IPv6 /64 that was in it before).
pub(super) const NFT: &str = r#"echo "nft $1" | head -n 1 >> "$at/calls"
case $1 in
  list) cat "$at/chain" ;;
  *"delete table"*) rm -f "$at/chain" "$at/set" ;;
  *"flush set"*"delete element"*) echo "Error: Could not process rule: No such file or directory" >&2; exit 1 ;;
  *drop*) echo "$1" | grep drop > "$at/chain"; touch "$at/set" ;;
  *) cat "$at/chain" > /dev/null || exit 1
    echo "$1" | while read -r verb what _ _ _ _ address _ time _; do
      case "$verb $what" in
        "flush set") : > "$at/set" ;;
        "add element") grep -q "^$address " "$at/set" || echo "$address $time" >> "$at/set" ;;
        "delete element") grep -q "^$address " "$at/set" || exit 1
          grep -v "^$address " "$at/set" > "$at/set.new"; mv "$at/set.new" "$at/set" ;;
      esac
    done ;;
esac"#;

/// What sshd says of the two lines `Port 22` and `Port 2222`.
pub(super) const TWO_PORTS: &str = "port 22\nport 2222\naddressfamily any\nlistenaddress [::]:22\nlistenaddress 0.0.0.0:22\n\
                         listenaddress [::]:2222\nlistenaddress 0.0.0.0:2222\nusepam yes\n";

const GUESSER: &str = "203.0.113.7";

/// A server: the files the guard reads, and its programs.
struct Server {
    dir: TempDir,
    start: Instant,
}

impl Server {
    /// One its owner connected: no choice, and no lockdown among its firewall rules.
    fn connected() -> Self {
        let server = Self { dir: TempDir::new("ssh-guard"), start: Instant::now() };
        server.program("sshd", SSHD);
        server.program("nft", NFT);
        server.program("journalctl", JOURNALCTL);
        server.write("journal", "");
        server.write("settings", TWO_PORTS);
        server.write("firewall.nft", "table inet weft {\n}\n");
        server
    }

    /// One Weft made.
    fn made() -> Self {
        let server = Self::connected();
        server.write("firewall.nft", &format!("table inet {LOCKDOWN_TABLE} {{\n}}\n"));
        server
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.at(name), text).unwrap();
    }

    fn remove(&self, name: &str) {
        std::fs::remove_file(self.at(name)).unwrap();
    }

    fn program(&self, name: &str, body: &str) {
        script(self.dir.path(), name, body);
    }

    /// The guard of a service that starts now.
    fn guard(&self) -> Guard {
        self.guard_within(Duration::from_secs(60))
    }

    fn guard_within(&self, limit: Duration) -> Guard {
        let programs =
            Programs { nft: self.at("nft"), sshd: self.at("sshd"), sshd_folder: self.at("run/sshd"), limit };
        let files = Files {
            choice: self.at("ssh-guard"),
            firewall: self.at("firewall.nft"),
            report: self.at("run/weft-runtime/ssh-guard.json"),
        };
        Guard::new(files, programs, reader(self.dir.path(), limit))
    }

    /// Has root write `choice` at second `second`.
    fn choose(&self, second: u64, choice: &str) {
        self.write("ssh-guard", choice);
        let file = std::fs::File::options().write(true).open(self.at("ssh-guard")).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_millis(at(second).as_millis())).unwrap();
    }

    /// Has sshd write `message` at each of `seconds`.
    fn logs(&self, message: &Value, seconds: impl IntoIterator<Item = u64>) {
        for second in seconds {
            log(self.dir.path(), at(second), BY_SSHD, message);
        }
    }

    /// Who is blocked, each with for how long from when that was written.
    fn blocked(&self) -> Vec<String> {
        let set = std::fs::read_to_string(self.at("set")).unwrap_or_default();
        set.lines().map(str::to_owned).collect()
    }

    /// Whether the report says on, and how many it says are blocked.
    fn report(&self) -> Option<(bool, u64)> {
        let text = std::fs::read_to_string(self.at("run/weft-runtime/ssh-guard.json")).ok()?;
        let report: GuardReport = serde_json::from_str(&text).unwrap();
        Some((report.on, report.blocked))
    }

    /// Has `guard` look as often as the service does from second `from` to second `to`, and answers its warnings.
    fn looks(&self, guard: &mut Guard, from: u64, to: u64) -> Vec<String> {
        let every = usize::try_from(LOOK_EVERY.as_secs()).unwrap();
        let ((), events) = traced(|| {
            for second in (from..=to).step_by(every) {
                guard.look(self.start + Duration::from_secs(second), at(second));
            }
        });
        let warning = |event: &TracedEvent| event.level == "WARN";
        events.iter().filter(|event| warning(event)).map(|event| event.fields["error"].clone()).collect()
    }

    /// The ports the table there names, where there is one.
    fn guarded(&self) -> Option<String> {
        let chain = std::fs::read_to_string(self.at("chain")).ok()?;
        Some(chain.split(['{', '}']).nth(1).unwrap().trim().to_owned())
    }

    fn calls(&self) -> Vec<String> {
        let calls = std::fs::read_to_string(self.at("calls")).unwrap_or_default();
        calls.lines().map(str::to_owned).collect()
    }
}

#[test]
fn guards_every_ssh_port_of_a_server_weft_made_and_a_second_start_leaves_who_is_blocked() {
    let server = Server::made();
    server.logs(&failure(GUESSER), [0; 5]);
    assert_eq!(server.looks(&mut server.guard(), 0, 0), [""; 0]);
    assert_eq!(server.guarded().as_deref(), Some("22, 2222"));
    let rules = std::fs::read_to_string(server.at("chain")).unwrap();
    assert_eq!(server.blocked(), ["203.0.113.7 600s"]);
    assert_eq!(server.looks(&mut server.guard(), 0, 60), [""; 0]);
    assert_eq!(std::fs::read_to_string(server.at("chain")).unwrap(), rules);
    assert_eq!(server.blocked(), ["203.0.113.7 600s"]);
}

#[test]
fn runs_nothing_on_a_connected_server_whose_root_said_nothing() {
    let server = Server::connected();
    server.logs(&failure(GUESSER), [0; 9]);
    assert_eq!(server.looks(&mut server.guard(), 0, 120), [""; 0]);
    assert_eq!(server.calls(), [""; 0]);
    assert!(!server.at("reads").exists(), "the journal is not read either");
    assert_eq!(server.report(), Some((false, 0)));
}

#[test]
fn follows_the_choice_within_ten_seconds() {
    let server = Server::connected();
    let mut guard = server.guard();
    server.looks(&mut guard, 0, 0);
    for (from, choice, guarded) in
        [(1, Some("on\n"), true), (12, Some("off\n"), false), (23, Some("on"), true), (34, None, false)]
    {
        match choice {
            Some(text) => server.write("ssh-guard", text),
            None => server.remove("ssh-guard"),
        }
        assert_eq!(server.looks(&mut guard, from, from + 9), [""; 0]);
        assert_eq!(server.guarded().is_some(), guarded, "{choice:?}");
    }
}

#[test]
fn removes_a_table_left_from_before_once_where_the_choice_is_off() {
    let server = Server::made();
    server.looks(&mut server.guard(), 0, 0);
    server.write("ssh-guard", "off");
    server.remove("calls");
    assert_eq!(server.looks(&mut server.guard(), 0, 200), [""; 0]);
    assert_eq!(server.guarded(), None);
    assert_eq!(server.calls().len(), 1, "removed, it is not removed again: {:?}", server.calls());
}

#[test]
fn is_off_and_says_why_once_where_the_choice_cannot_be_read() {
    let server = Server::made();
    let mut guard = server.guard();
    server.looks(&mut guard, 0, 0);
    server.write("ssh-guard", "yes");
    let warned = server.looks(&mut guard, 5, 200);
    assert_eq!(warned, ["/etc/weft/ssh-guard holds neither on nor off: `yes`"]);
    assert_eq!(server.guarded(), None);
}

#[test]
fn has_a_table_back_within_a_minute_and_leaves_one_that_is_as_it_was() {
    let server = Server::made();
    let mut guard = server.guard();
    server.looks(&mut guard, 0, 0);
    server.remove("calls");
    server.looks(&mut guard, 5, 60);
    assert_eq!(server.calls(), ["sshd -T", "nft list"], "looked at, and not loaded again");
    server.remove("chain");
    server.looks(&mut guard, 61, 120);
    assert_eq!(server.guarded().as_deref(), Some("22, 2222"));
}

#[test]
fn follows_sshds_ports_within_a_minute_and_leaves_who_is_blocked() {
    let server = Server::made();
    let mut guard = server.guard();
    server.looks(&mut guard, 0, 0);
    server.write("set", "203.0.113.7");
    server.write("settings", "port 2200\nlistenaddress [::]:2200\nlistenaddress 0.0.0.0:2200\n");
    server.looks(&mut guard, 1, 60);
    assert_eq!(server.guarded().as_deref(), Some("2200"));
    assert_eq!(std::fs::read_to_string(server.at("set")).unwrap(), "203.0.113.7");
}

/// sshd's settings of two ports, with these three as they are given.
fn settings(dns: &str, pam: &str, keyboard: &str) -> String {
    let ports = TWO_PORTS.replace("usepam yes\n", "");
    format!("{ports}usepam {pam}\nkbdinteractiveauthentication {keyboard}\nusedns {dns}\n")
}

#[test]
fn says_once_that_wrong_passwords_through_keyboard_interactive_are_not_counted_and_blocks_as_before() {
    let server = Server::made();
    server.write("settings", &settings("yes", "yes", "yes"));
    let mut guard = server.guard();
    assert_eq!(server.looks(&mut guard, 0, 200), [HOST_NAMES]);
    server.logs(&failure(GUESSER), [201; 5]);
    assert_eq!(server.looks(&mut guard, 205, 205), [""; 0]);
    assert_eq!((server.blocked().len(), server.report()), (1, Some((true, 1))));
    let told = std::fs::read_to_string(server.at("run/weft-runtime/ssh-guard.json")).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&told).unwrap().as_object().unwrap().len(), 3, "{told}");

    // sshd that cannot be asked does not say that it is over.
    server.program("sshd", "exit 255");
    assert_eq!(server.looks(&mut guard, 206, 260).len(), 1, "of sshd alone");
    server.program("sshd", SSHD);
    assert_eq!(server.looks(&mut guard, 261, 320), [""; 0]);

    server.write("settings", &settings("no", "yes", "yes"));
    assert_eq!(server.looks(&mut guard, 321, 380), [""; 0]);
    server.write("settings", &settings("yes", "yes", "yes"));
    assert_eq!(server.looks(&mut guard, 381, 500), [HOST_NAMES], "said again after it was over");
}

#[test]
fn says_nothing_of_uncounted_passwords_where_one_of_the_three_settings_is_no() {
    for (dns, pam, keyboard) in [("no", "yes", "yes"), ("yes", "no", "yes"), ("yes", "yes", "no")] {
        let server = Server::made();
        server.write("settings", &settings(dns, pam, keyboard));
        assert_eq!(server.looks(&mut server.guard(), 0, 60), [""; 0], "{dns} {pam} {keyboard}");
    }
}

#[test]
fn says_nothing_of_uncounted_passwords_and_asks_sshd_nothing_while_it_is_off() {
    let server = Server::connected();
    server.write("settings", &settings("yes", "yes", "yes"));
    let mut guard = server.guard();
    assert_eq!(server.looks(&mut guard, 0, 60), [""; 0]);
    assert_eq!(server.calls(), [""; 0]);
    server.write("ssh-guard", "on");
    assert_eq!(server.looks(&mut guard, 61, 120), [HOST_NAMES]);
    server.write("ssh-guard", "off");
    server.remove("calls");
    assert_eq!(server.looks(&mut guard, 121, 180), [""; 0]);
    assert!(!server.calls().iter().any(|call| call.starts_with("sshd")), "{:?}", server.calls());
    server.write("ssh-guard", "on");
    assert_eq!(server.looks(&mut guard, 181, 240), [HOST_NAMES], "on again, it says so again");
}

#[test]
fn makes_no_table_and_leaves_one_that_is_there_where_sshd_cannot_be_asked() {
    let server = Server::made();
    server.program("sshd", "echo 'Bad configuration option: Prot' >&2; exit 255");
    let mut guard = server.guard();
    let warned = server.looks(&mut guard, 0, 200);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].starts_with("sshd failed (") && warned[0].contains("option: Prot"), "{warned:?}");
    assert_eq!(server.calls(), [""; 0], "nft is not started");
    server.program("sshd", SSHD);
    assert_eq!(server.looks(&mut guard, 201, 260), [""; 0]);
    assert_eq!(server.guarded().as_deref(), Some("22, 2222"), "tried again later");
    server.remove("sshd");
    assert_eq!(server.looks(&mut guard, 261, 500), ["sshd is not installed"], "said again after it was over");
    assert_eq!(server.guarded().as_deref(), Some("22, 2222"));
}

#[test]
fn says_once_that_nft_is_missing_or_does_not_take_the_rules_and_tries_again() {
    let server = Server::made();
    let mut guard = server.guard();
    server.remove("nft");
    assert_eq!(server.looks(&mut guard, 0, 200), ["nft is not installed"]);
    server.program("nft", "echo 'Error: Could not process rule' >&2; exit 1");
    let warned = server.looks(&mut guard, 201, 400);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].ends_with("Error: Could not process rule"), "{warned:?}");
    server.program("nft", NFT);
    assert_eq!(server.looks(&mut guard, 401, 460), [""; 0]);
    assert_eq!(server.guarded().as_deref(), Some("22, 2222"));
}

#[test]
fn waits_for_no_program_past_its_limit() {
    let server = Server::made();
    server.program("sshd", "exec sleep 600");
    let warned = server.looks(&mut server.guard_within(Duration::from_millis(100)), 0, 0);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].ends_with("/sshd had not ended after 100 ms, and was stopped"), "{warned:?}");
}
