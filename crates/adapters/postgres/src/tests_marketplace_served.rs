//! A service's Postgres for the tests of what undoes a linked app's changes: the template's own `start.sh` and its own rules of who may connect.
//!
//! Each has a server of its own, as the one the other tests share asks nobody for a password and was not started by that
//! script. In place of the image's entrypoint stands `ENTRYPOINT`, which does what that one does with the first start.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{MetadataExt, chown};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use weft_testkit::time_that_ran::Limit;

use super::template;

pub(super) const ENTRYPOINT: &str = r#"#!/bin/sh
set -e
shift
if [ ! -e "$PGDATA/PG_VERSION" ]; then
    initdb --username=postgres --auth-host=scram-sha-256 --encoding=UTF8 --no-sync >/dev/null
    pg_ctl --options="-c listen_addresses= -k $PGHOST" --silent --wait start >/dev/null
    sh "$PGHOST/weft.sh"
    pg_ctl --mode=fast --silent --wait stop
    echo "the first start is over"
fi
exec postgres -k "$PGHOST" -c listen_addresses=127.0.0.1 -c fsync=off "$@"
"#;

pub(super) const OVER_THE_NETWORK: &[&str] = &["-h", "127.0.0.1"];

/// Longer than a busy machine holds a program up.
const PATIENCE: Duration = Duration::from_secs(60);

pub(super) struct Served {
    pub(super) folder: weft_testkit::TempDir,
    /// Another one at each start.
    port: u16,
    /// The one in `DATABASE_URL`.
    password: String,
    /// Whom Postgres runs as, where the tests are root's: it refuses to be.
    user: Option<u32>,
    running: Option<Child>,
}

impl Served {
    /// One that was started for the first time, by `start.sh`, with a hundred rows in `kept`. Its loop has written the
    /// password, so it writes no more and ends no session before a test's app changes something.
    pub(super) fn started() -> Self {
        let this =
            Self::started_with("case $kept in SCRAM*) echo wrote ;; esac; echo looked; sleep 1", ENTRYPOINT);
        this.waits_until("written", || this.said().contains("wrote\n"));
        this.filled()
    }

    /// How often the loop has looked.
    pub(super) fn looks(&self) -> usize {
        self.said().matches("looked\n").count()
    }

    /// One whose loop does `pause` where the template's waits for its next look.
    pub(super) fn started_with(pause: &str, entrypoint: &str) -> Self {
        let folder = weft_testkit::TempDir::new("served");
        for file in template().files {
            let name = file.path.rsplit_once('/').unwrap().1;
            let quick = file.contents.replace("sleep 30", pause);
            let here = quick.replace("/etc/weft/", &format!("{}/", folder.path().display()));
            std::fs::write(folder.path().join(name), here).unwrap();
        }
        weft_testkit::write_program(&folder.path().join("docker-entrypoint.sh"), entrypoint);
        let user = (folder.path().metadata().unwrap().uid() == 0).then(|| {
            let id = Command::new("id").args(["-u", "postgres"]).output().unwrap();
            String::from_utf8(id.stdout).unwrap().trim().parse().unwrap()
        });
        chown(folder.path(), user, None).unwrap();
        let password = weft_testkit::real::random_hex(16);
        let mut this = Self { folder, port: 0, password, user, running: None };
        this.starts(template().command);
        this
    }

    pub(super) fn filled(self) -> Self {
        self.app("CREATE TABLE kept AS SELECT generate_series(1, 100) AS id");
        self
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        let folder = self.folder.path();
        let path = std::env::var_os("PATH").unwrap();
        let path = [folder.to_owned(), binaries()].into_iter().chain(std::env::split_paths(&path));
        command.env("PATH", std::env::join_paths(path).unwrap()).current_dir(folder);
        command.env("PGHOST", folder).env("PGPORT", self.port.to_string()).env("PGDATA", folder.join("data"));
        if let Some(user) = self.user {
            command.uid(user);
        }
        command
    }

    /// Runs `words`, whose files are in its folder, until Postgres takes connections. Where another test took the port
    /// first, it does so again with another.
    pub(super) fn starts(&mut self, words: &[&str]) {
        for _ in 0..20 {
            self.port = weft_testkit::free_port();
            let before = self.said().len();
            self.running = Some(self.runs(words));
            if self.answers() {
                return;
            }
            self.stops();
            let said = self.said();
            assert!(said[before..].contains("could not bind"), "it ended: {said}");
        }
        panic!("each port was taken: {}", self.said());
    }

    /// Runs `words` as the service does, in the process group of what runs already, and gathers what they print.
    pub(super) fn runs(&self, words: &[&str]) -> Child {
        let folder = format!("{}/", self.folder.path().display());
        let words: Vec<_> = words.iter().map(|word| word.replace("/etc/weft/", &folder)).collect();
        let said = std::fs::File::options().create(true).append(true).open(self.said_in()).unwrap();
        let mut command = self.command(&words[0]);
        command.args(&words[1..]).env("POSTGRES_PASSWORD", &self.password);
        command.process_group(self.running.as_ref().map_or(0, |running| running.id().cast_signed()));
        command.stdin(Stdio::null()).stdout(said.try_clone().unwrap()).stderr(said);
        command.spawn().unwrap()
    }

    /// Waits until Postgres takes connections, or says that it ended. It is asked on its own socket, where no other test's
    /// server answers, and which it opens once it has the port. The first start's own server listens on no port.
    fn answers(&mut self) -> bool {
        let limit = Limit::of(PATIENCE);
        let words = ["-XqAt", "-U", "postgres", "-d", "postgres", "-c", "SHOW listen_addresses"];
        while self.command("psql").args(words).output().unwrap().stdout != b"127.0.0.1\n" {
            if self.running.as_mut().unwrap().try_wait().unwrap().is_some() {
                return false;
            }
            assert!(!limit.is_over(), "no answer in {PATIENCE:?}: {}", self.said());
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    }

    /// As the agent stops it (`INT`), and what is left of its container is gone with it.
    pub(super) fn stops(&mut self) {
        let Some(mut running) = self.running.take() else { return };
        kill("-INT", &running.id().to_string());
        running.wait().unwrap();
        kill("-KILL", &format!("-{}", running.id()));
    }

    fn said_in(&self) -> PathBuf {
        self.folder.path().join("said")
    }

    /// All that the service printed.
    pub(super) fn said(&self) -> String {
        std::fs::read_to_string(self.said_in()).unwrap_or_default()
    }

    pub(super) fn waits_until(&self, what: &str, mut is_so: impl FnMut() -> bool) {
        let limit = Limit::of(PATIENCE);
        while !is_so() {
            assert!(!limit.is_over(), "not {what} in {PATIENCE:?}: {}", self.said());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// A `psql` of `weft`'s that ends at its first error, `by` the way it says: the container's own socket is `[]`.
    pub(super) fn session(&self, by: &[&str]) -> Command {
        let mut command = self.command("psql");
        command.args(["-XqAtw", "-v", "ON_ERROR_STOP=1", "-U", "weft", "-d", "neondb"]).args(by);
        command.env("PGPASSWORD", &self.password);
        command
    }

    /// Over the network, as a linked project with that password.
    pub(super) fn signs_in(&self, password: &str, sql: &str) -> Output {
        self.session(OVER_THE_NETWORK).args(["-c", sql]).env("PGPASSWORD", password).output().unwrap()
    }

    /// Whether the `DATABASE_URL` the projects have leads in.
    pub(super) fn lets_in(&self) -> bool {
        self.signs_in(&self.password, "SELECT 1").status.success()
    }

    pub(super) fn app(&self, sql: &str) -> String {
        let out = self.signs_in(&self.password, sql);
        assert!(out.status.success(), "{sql}: {}{}", String::from_utf8_lossy(&out.stderr), self.said());
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    /// As the superuser, on the container's own socket.
    pub(super) fn admin(&self, sql: &str) -> String {
        let words = ["-XqAt", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", "postgres", "-c", sql];
        let out = self.command("psql").args(words).output().unwrap();
        assert!(out.status.success(), "{sql}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    /// What Postgres keeps of the password: another text each time one is set, also the same one.
    pub(super) fn kept(&self) -> String {
        self.admin("SELECT rolpassword FROM pg_authid WHERE rolname = 'weft'")
    }

    /// The data is as it was, Postgres never took the end of a program for a crash of its own, and nothing that was
    /// printed holds the password or what is made of it.
    pub(super) fn is_as_it_was(&self) {
        assert_eq!(self.app("SELECT count(*) FROM kept"), "100");
        let said = self.said();
        for never in ["terminating any other active server processes", &self.password, "SCRAM-SHA-256$"] {
            assert!(!said.contains(never), "{never}: {said}");
        }
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.stops();
    }
}

/// The first line it answers with, or nothing where it ended.
pub(super) fn told(session: &mut Child, sql: &str) -> String {
    session.stdin.as_mut().unwrap().write_all(sql.as_bytes()).unwrap();
    let mut said = String::new();
    BufReader::new(session.stdout.as_mut().unwrap()).read_line(&mut said).unwrap();
    said
}

/// Whether there was such a process, or group of them.
pub(super) fn kill(signal: &str, id: &str) -> bool {
    Command::new("kill").args([signal, "--", id]).stderr(Stdio::null()).status().unwrap().success()
}

/// Where `initdb` and `postgres` are, which Debian leaves out of `PATH`: as `cargo xtask test` finds them.
fn binaries() -> PathBuf {
    if let Some(folder) = std::env::var_os("WEFT_POSTGRES_BIN") {
        return folder.into();
    }
    let all = std::fs::read_dir("/usr/lib/postgresql").into_iter().flatten().flatten();
    let release = |path: &PathBuf| path.file_name()?.to_str()?.parse::<u32>().ok();
    let newest = all.map(|entry| entry.path()).max_by_key(release);
    newest.map(|newest| newest.join("bin")).unwrap_or_default()
}
