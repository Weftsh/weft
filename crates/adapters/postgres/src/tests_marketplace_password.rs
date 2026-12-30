//! The catalog's Postgres as a service runs it, by its own `start.sh` and its own rules of who may connect: a linked app
//! that changes the password every linked project signs in with does not keep the others out (decision 2377,
//! `specs/tla/ServicePassword.tla`).
//!
//! Each test has a server of its own, as the one the others share asks nobody for a password and was not started by that
//! script. In place of the image's entrypoint stands `ENTRYPOINT`, which does what that one does with the first start.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{MetadataExt, chown};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use super::template;

const ENTRYPOINT: &str = r#"#!/bin/sh
set -e
shift
if [ ! -e "$PGDATA/PG_VERSION" ]; then
    initdb --username=postgres --auth-host=scram-sha-256 --encoding=UTF8 --no-sync >/dev/null
    pg_ctl --options="-c listen_addresses= -k $PGHOST" --silent --wait start >/dev/null
    sh "$PGHOST/weft.sh"
    pg_ctl --mode=fast --silent --wait stop
fi
exec postgres -k "$PGHOST" -c listen_addresses=127.0.0.1 -c fsync=off "$@"
"#;

/// Longer than a busy machine holds a program up.
const PATIENCE: Duration = Duration::from_secs(60);

struct Served {
    folder: weft_testkit::TempDir,
    /// Another one at each start.
    port: u16,
    /// The one in `DATABASE_URL`.
    password: String,
    /// Whom Postgres runs as, where the tests are root's: it refuses to be.
    user: Option<u32>,
    running: Option<Child>,
}

impl Served {
    /// One that was started for the first time, by `start.sh`, with a hundred rows in `kept`. Its loop has looked once, so
    /// no change of a test's meets the write of that.
    fn started() -> Self {
        let this = Self::started_with("echo looked; sleep 1");
        this.waits_until("looked", || this.looks() > 0);
        this
    }

    /// How often the loop has looked.
    fn looks(&self) -> usize {
        self.said().matches("looked\n").count()
    }

    /// One whose loop does `pause` where the template's waits for its next look.
    fn started_with(pause: &str) -> Self {
        let folder = weft_testkit::TempDir::new("served");
        for file in template().files {
            let name = file.path.rsplit_once('/').unwrap().1;
            let quick = file.contents.replace("sleep 30", pause);
            let here = quick.replace("/etc/weft/", &format!("{}/", folder.path().display()));
            std::fs::write(folder.path().join(name), here).unwrap();
        }
        weft_testkit::write_program(&folder.path().join("docker-entrypoint.sh"), ENTRYPOINT);
        let user = (folder.path().metadata().unwrap().uid() == 0).then(|| {
            let id = Command::new("id").args(["-u", "postgres"]).output().unwrap();
            String::from_utf8(id.stdout).unwrap().trim().parse().unwrap()
        });
        chown(folder.path(), user, None).unwrap();
        let password = weft_testkit::real::random_hex(16);
        let mut this = Self { folder, port: 0, password, user, running: None };
        this.starts(template().command);
        this.app("CREATE TABLE kept AS SELECT generate_series(1, 100) AS id");
        this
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
    fn starts(&mut self, words: &[&str]) {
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
    fn runs(&self, words: &[&str]) -> Child {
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
        let began = Instant::now();
        let words = ["-XqAt", "-U", "postgres", "-d", "postgres", "-c", "SHOW listen_addresses"];
        while self.command("psql").args(words).output().unwrap().stdout != b"127.0.0.1\n" {
            if self.running.as_mut().unwrap().try_wait().unwrap().is_some() {
                return false;
            }
            assert!(began.elapsed() < PATIENCE, "no answer in {PATIENCE:?}: {}", self.said());
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    }

    /// As the agent stops it (`INT`), and what is left of its container is gone with it.
    fn stops(&mut self) {
        let Some(mut running) = self.running.take() else { return };
        kill("-INT", &running.id().to_string());
        running.wait().unwrap();
        kill("-KILL", &format!("-{}", running.id()));
    }

    fn said_in(&self) -> PathBuf {
        self.folder.path().join("said")
    }

    /// All that the service printed.
    fn said(&self) -> String {
        std::fs::read_to_string(self.said_in()).unwrap_or_default()
    }

    fn waits_until(&self, what: &str, mut is_so: impl FnMut() -> bool) {
        let began = Instant::now();
        while !is_so() {
            assert!(began.elapsed() < PATIENCE, "not {what} in {PATIENCE:?}: {}", self.said());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// A `psql` of `weft`'s that ends at its first error, `by` the way it says: the container's own socket is `[]`.
    fn session(&self, by: &[&str]) -> Command {
        let mut command = self.command("psql");
        command.args(["-XqAtw", "-v", "ON_ERROR_STOP=1", "-U", "weft", "-d", "neondb"]).args(by);
        command.env("PGPASSWORD", &self.password);
        command
    }

    /// Over the network, as a linked project with that password.
    fn signs_in(&self, password: &str, sql: &str) -> Output {
        self.session(OVER_THE_NETWORK).args(["-c", sql]).env("PGPASSWORD", password).output().unwrap()
    }

    /// Whether the `DATABASE_URL` the projects have leads in.
    fn lets_in(&self) -> bool {
        self.signs_in(&self.password, "SELECT 1").status.success()
    }

    fn app(&self, sql: &str) -> String {
        let out = self.signs_in(&self.password, sql);
        assert!(out.status.success(), "{sql}: {}{}", String::from_utf8_lossy(&out.stderr), self.said());
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    /// As the superuser, on the container's own socket.
    fn admin(&self, sql: &str) -> String {
        let words = ["-XqAt", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", "postgres", "-c", sql];
        let out = self.command("psql").args(words).output().unwrap();
        assert!(out.status.success(), "{sql}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    /// What Postgres keeps of the password: another text each time one is set, also the same one.
    fn kept(&self) -> String {
        self.admin("SELECT rolpassword FROM pg_authid WHERE rolname = 'weft'")
    }

    /// The data is as it was, Postgres never took the end of a program for a crash of its own, and nothing that was
    /// printed holds the password or what is made of it.
    fn is_as_it_was(&self) {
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

/// Whether there was such a process, or group of them.
fn kill(signal: &str, id: &str) -> bool {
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

/// The service without `start.sh`, so nothing sets the password back.
const ALONE: [&str; 4] = ["docker-entrypoint.sh", "postgres", "-c", "hba_file=/etc/weft/pg_hba.conf"];
const OVER_THE_NETWORK: &[&str] = &["-h", "127.0.0.1"];

/// What a linked app may do to the password, and what becomes of every role by it.
const CHANGES: [&str; 2] = ["ALTER ROLE weft PASSWORD 'theirs'", "ALTER ROLE weft PASSWORD NULL"];
const RIGHTS: &str = "SELECT rolname, rolsuper, rolcreaterole, rolcreatedb, rolreplication, rolbypassrls, rolconnlimit,
    rolpassword IS NULL, ARRAY(SELECT roleid::regrole FROM pg_auth_members WHERE member = pg_authid.oid ORDER BY 1)
    FROM pg_authid ORDER BY 1";

#[test]
fn a_password_a_linked_app_changed_or_took_away_is_set_back_while_the_service_runs() {
    let service = Served::started();
    let rights = service.admin(RIGHTS);
    assert!(rights.contains("\nweft_dump|f|f|f|f|t|-1|t|"), "it has no password: {rights}");
    for change in CHANGES {
        let before = service.kept();
        service.app(change);
        service.waits_until(change, || service.lets_in());
        assert_ne!(service.kept(), before, "it was changed, and set back");
        assert!(!service.signs_in("theirs", "SELECT 1").status.success(), "with the app's own");
    }
    assert_eq!(service.admin(RIGHTS), rights);
    service.is_as_it_was();
}

#[test]
fn a_password_a_linked_app_changed_or_took_away_is_set_back_when_the_service_starts() {
    let mut service = Served::started();
    for change in CHANGES {
        service.stops();
        service.starts(&ALONE);
        service.app(change);
        assert!(!service.lets_in(), "{change}");
        service.stops();
        service.starts(template().command);
        service.waits_until(change, || service.lets_in());
    }
    service.is_as_it_was();
}

/// Postgres goes on with a statement whose client is gone, so an unlink ends neither of these: a change every moment, and
/// a transaction that has the role's row for good.
#[test]
fn a_password_is_set_back_and_stays_when_an_app_is_cut_off_and_its_statement_runs_on() {
    let service = Served::started();
    let changes = "DO $$ BEGIN LOOP ALTER ROLE weft PASSWORD 'theirs'; COMMIT; PERFORM pg_sleep(0.05); END LOOP; END $$";
    let holds = "DO $$ BEGIN LOOP PERFORM pg_sleep(0.05); END LOOP; END $$";
    for runs_on in [&[changes][..], &[CHANGES[0], "BEGIN", "ALTER ROLE weft PASSWORD 'again'", holds]] {
        while !cut_off(&service, runs_on) {
            service.waits_until("set back", || service.lets_in());
        }
        service.waits_until("set back", || service.lets_in());
        // Longer than between two changes, and than between two looks.
        let looks = service.looks();
        service.waits_until("looked again", || {
            assert!(service.lets_in(), "{runs_on:?}: {}", service.said());
            service.looks() >= looks + 3
        });
        assert_eq!(service.admin(RUNNING_ON), "0", "{runs_on:?}");
    }
    service.is_as_it_was();
}

const RUNNING_ON: &str = "SELECT count(*) FROM pg_stat_activity WHERE usename = 'weft' AND state = 'active' AND query LIKE '%pg_sleep%'";

/// Kills an app that has changed the password while its last statement runs. False where the loop was first.
fn cut_off(service: &Served, statements: &[&str]) -> bool {
    let before = service.kept();
    let mut command = service.session(OVER_THE_NETWORK);
    command.args(statements.iter().flat_map(|sql| ["-c", sql]));
    let mut app = command.spawn().unwrap();
    let mut ended = false;
    service.waits_until("changed", || {
        ended = app.try_wait().unwrap().is_some();
        ended || (service.kept() != before && service.admin(RUNNING_ON) == "1")
    });
    if !ended {
        app.kill().unwrap();
        app.wait().unwrap();
    }
    !ended
}

/// What a restore does as `weft` it does on the container's own socket, and that is let finish. So is, at the first look
/// after a start, what an app has begun since: only where that look had to give up does the next one end it.
#[test]
fn a_try_that_waits_for_the_roles_row_is_tried_again_until_it_is_set_back() {
    let mut service = Served::started();
    let keeps = service.folder.path().join("keep-password.sh");
    let quick = std::fs::read_to_string(&keeps).unwrap().replace("'10s'", "'1s'");
    std::fs::write(&keeps, quick).unwrap();
    let gave_up =
        |service: &Served| service.said().matches("canceling statement due to statement timeout").count();
    for (by, end) in [(&[][..], Some("COMMIT;\n")), (&[], None), (OVER_THE_NETWORK, None)] {
        service.stops();
        service.starts(&ALONE);
        let mut held = holds(&service, by);
        let (before, looks) = (gave_up(&service), service.looks());
        let mut loops = service.runs(&["sh", "/etc/weft/keep-password.sh"]);
        if by.is_empty() {
            service.waits_until("tried twice", || service.looks() >= looks + 2);
            assert!(!service.lets_in(), "the second look ended it");
            match end {
                Some(end) => held.stdin.as_mut().unwrap().write_all(end.as_bytes()).unwrap(),
                None => held.kill().unwrap(),
            }
        }
        service.waits_until("set back", || service.lets_in());
        assert!(gave_up(&service) > before, "the first look ended it");
        drop(held.stdin.take());
        let went_on = held.wait().unwrap().success();
        assert!(went_on || end.is_none(), "it was ended");
        service.stops();
        loops.wait().unwrap();
    }
    service.starts(template().command);
    service.is_as_it_was();
}

/// The apps come back as soon as Postgres takes connections, and the loop writes the password at each start.
#[test]
fn the_first_look_after_a_start_ends_no_session() {
    let mut service = Served::started();
    service.stops();
    service.starts(&ALONE);
    let (before, looks) = (service.kept(), service.looks());
    let mut app =
        service.session(OVER_THE_NETWORK).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    assert_eq!(told(&mut app, "SELECT 'here';\n"), "here\n");
    let mut loops = service.runs(&["sh", "/etc/weft/keep-password.sh"]);
    service.waits_until("looked twice", || service.looks() >= looks + 2);
    assert_ne!(service.kept(), before, "it was written");
    assert_eq!(told(&mut app, "SELECT 'still here';\n"), "still here\n");
    drop(app.stdin.take());
    app.wait().unwrap();
    service.stops();
    loops.wait().unwrap();
}

/// Its parent is Postgres, which takes a child that ends with an error for a crash of its own. So does a shell that cannot
/// start one more program.
#[test]
fn postgres_goes_on_when_what_sets_the_password_back_ends_with_an_error() {
    let service = Served::started_with("echo \"gone: $$.\"; exit 2");
    let gone = || Some(service.said().split_once("gone: ")?.1.split_once('.')?.0.to_owned());
    service.waits_until("gone", || gone().is_some());
    // From then on Postgres knows how it ended, and takes no connection before it has done what it does about that.
    service.waits_until("taken note of", || !kill("-0", &gone().unwrap()));
    service.is_as_it_was();
}

/// A session that changed the password, and has a second change of it open.
fn holds(service: &Served, by: &[&str]) -> Child {
    let mut held = service.session(by).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let sql = "ALTER ROLE weft PASSWORD 'theirs'; BEGIN; ALTER ROLE weft PASSWORD 'again'; SELECT 'held';\n";
    assert_eq!(told(&mut held, sql), "held\n");
    held
}

/// The first line it answers with, or nothing where it ended.
fn told(session: &mut Child, sql: &str) -> String {
    session.stdin.as_mut().unwrap().write_all(sql.as_bytes()).unwrap();
    let mut said = String::new();
    BufReader::new(session.stdout.as_mut().unwrap()).read_line(&mut said).unwrap();
    said
}
