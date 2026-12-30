//! `ssh-guard.feature`: the command root runs on a server beside its runtime service's guard, with the server's files in
//! a folder and stand-ins for its programs (decision 2042).

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_agent::ssh_guard::Guard;
use weft_agent::ssh_guard::command::SshGuardCommand;
use weft_testkit::{TempDir, traced};

use super::comes_to::comes_to;
use super::https::ANSWERED_WITHIN;
use crate::world::{Outcome, Weft};

/// Writes the programs the guard runs. sshd is set as the file `settings` says, and the firewall has Weft's table while
/// there is a file `table`. A shell writes them: a program this process has open to write cannot be run.
const PROGRAMS: &str = r#"cd "$1" && at=$PWD
put() { { echo '#!/bin/sh'; echo "at='$at'"; cat; } > "$1.new" && chmod 755 "$1.new" && mv "$1.new" "$1"; }
put sshd <<'END'
cat "$at/settings"
END
echo 'listenaddress 0.0.0.0:22' > settings
put setpriv <<'END'
exec setpriv "$@"
END
put journalctl <<'END'
echo '{}'
END
put nft <<'END'
case $1 in
  list) cat "$at/table" ;;
  *"delete table"*) rm -f "$at/table" ;;
  *drop*) echo "$1" > "$at/table" ;;
esac
END"#;

/// How long the command waits for a service that does not run: whatever it is, nothing comes.
const STOPPED_SERVICE: Duration = Duration::from_millis(300);

/// A server, whose runtime service looks at root's choice all the while where it runs.
#[derive(Debug)]
pub(crate) struct GuardedServer {
    dir: TempDir,
    stopped: Arc<AtomicBool>,
    /// What its runtime service has logged so far, the oldest first.
    log: Arc<Mutex<Vec<String>>>,
    service: Option<JoinHandle<()>>,
}

impl GuardedServer {
    fn stopped() -> Self {
        let dir = TempDir::new("guarded-server");
        let wrote = Command::new("sh").args(["-c", PROGRAMS, "sh"]).arg(dir.path()).status().unwrap();
        assert!(wrote.success(), "{wrote}");
        Self { dir, stopped: Arc::default(), log: Arc::default(), service: None }
    }

    fn running() -> Self {
        let mut server = Self::stopped();
        let (root, stopped) = (server.dir.path().to_owned(), Arc::clone(&server.stopped));
        let log = Arc::clone(&server.log);
        server.service = Some(std::thread::spawn(move || {
            let mut guard = Guard::under(&root, &root);
            while !stopped.load(Ordering::Relaxed) {
                let ((), said) = traced(|| guard.look_now());
                log.lock().unwrap().extend(said.iter().map(|event| event.message().to_owned()));
                std::thread::sleep(Duration::from_millis(20));
            }
        }));
        server
    }

    /// On a thread of its own: the command waits for the service, and other scenarios go on meanwhile.
    async fn runs(&self, word: String, as_root: bool) -> Outcome {
        let within = if self.service.is_some() { ANSWERED_WITHIN } else { STOPPED_SERVICE };
        let command = SshGuardCommand::under(self.dir.path(), within);
        let answer = tokio::task::spawn_blocking(move || command.answer(&[&word], as_root)).await.unwrap();
        let (stdout, stderr) =
            if answer.code == 0 { (answer.said, String::new()) } else { (String::new(), answer.said) };
        Outcome { code: answer.code, stdout, stderr }
    }
}

impl Drop for GuardedServer {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(service) = self.service.take() {
            let _ = service.join();
        }
    }
}

fn server(world: &Weft) -> &GuardedServer {
    world.ssh_guarded.as_ref().expect("no server was connected")
}

#[given(regex = r"^a connected server whose runtime service is (running|stopped)$")]
fn connected(world: &mut Weft, is: String) {
    let server = if is == "running" { GuardedServer::running() } else { GuardedServer::stopped() };
    world.ssh_guarded = Some(server);
}

/// `sshd -T` says a setting's name in small letters. The guard asks sshd nothing until it is on.
#[given(expr = "its sshd is set to {string}, {string} and {string}")]
fn sshd_is_set(world: &mut Weft, first: String, second: String, third: String) {
    let file = server(world).dir.path().join("settings");
    let before = std::fs::read_to_string(&file).unwrap();
    let set = [first, second, third].join("\n").to_lowercase();
    std::fs::write(file, format!("{before}{set}\n")).unwrap();
}

#[when(regex = r"^(root|somebody who is not root) there runs `weft-ssh-guard (\w+)`$")]
async fn runs(world: &mut Weft, who: String, word: String) {
    world.last = Some(server(world).runs(word, who == "root").await);
}

#[then(regex = r#"^`weft-ssh-guard status` there says "(.+)"$"#)]
async fn status_says(world: &mut Weft, words: String) {
    // The service may still be at its first look.
    let look = async || server(world).runs("status".to_owned(), true).await;
    comes_to(ANSWERED_WITHIN, "the status", look, |status| {
        status.code == 0 && status.stdout.contains(&words) && !status.stdout.contains("not at work")
    })
    .await;
}

#[then(regex = r#"^it answers "(.+)"$"#)]
fn says(world: &mut Weft, words: String) {
    let last = world.last.as_ref().unwrap();
    assert!(last.code == 0 && last.stdout.contains(&words), "{last:?}");
}

#[then(regex = r#"^it fails, and says "(.+)"$"#)]
fn fails(world: &mut Weft, words: String) {
    let last = world.last.as_ref().unwrap();
    assert!(last.code == 1 && last.stderr.contains(&words), "{last:?}");
}

#[then(regex = r"^that server's firewall (can shut an address|shuts nobody) out of SSH$")]
fn firewall(world: &mut Weft, does: String) {
    let there = server(world).dir.path().join("table").exists();
    assert_eq!(there, does == "can shut an address");
}

#[then(expr = "its runtime service's log says {string}")]
async fn log_says(world: &mut Weft, words: String) {
    let look = async || server(world).log.lock().unwrap().clone();
    comes_to(ANSWERED_WITHIN, "the runtime service's log", look, |log| {
        log.iter().any(|line| line.contains(&words))
    })
    .await;
}
