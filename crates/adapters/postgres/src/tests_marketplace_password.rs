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
    port: u16,
    /// The one in `DATABASE_URL`.
    password: String,
    /// Whom Postgres runs as, where the tests are root's: it refuses to be.
    user: Option<u32>,
    running: Option<Child>,
}

impl Served {
    /// One that was started for the first time, by `start.sh`, with a hundred rows in `kept`.
    fn started() -> Self {
        Self::started_with("sleep 1")
    }

    /// One whose loop does `pause` where the template's waits for its next look.
    fn started_with(pause: &str) -> Self {
        let folder = weft_testkit::TempDir::new("served");
        for file in template().files {
            let name = file.path.rsplit_once('/').unwrap().1;
            // And it waits less long for a transaction of the app's.
            let quick = file.contents.replace("sleep 30", pause).replace("'10s'", "'1s'");
            let here = quick.replace("/etc/weft/", &format!("{}/", folder.path().display()));
            std::fs::write(folder.path().join(name), here).unwrap();
        }
        weft_testkit::write_program(&folder.path().join("docker-entrypoint.sh"), ENTRYPOINT);
        let user = (folder.path().metadata().unwrap().uid() == 0).then(|| {
            let id = Command::new("id").args(["-u", "postgres"]).output().unwrap();
            String::from_utf8(id.stdout).unwrap().trim().parse().unwrap()
        });
        chown(folder.path(), user, None).unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let password = weft_testkit::real::random_hex(16);
        let mut this = Self { folder, port, password, user, running: None };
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

    /// Runs `words`, whose files are in its folder, until Postgres takes connections over the network.
    fn starts(&mut self, words: &[&str]) {
        let folder = format!("{}/", self.folder.path().display());
        let words: Vec<_> = words.iter().map(|word| word.replace("/etc/weft/", &folder)).collect();
        let said = std::fs::File::options().create(true).append(true).open(self.said_in()).unwrap();
        let mut command = self.command(&words[0]);
        command.args(&words[1..]).env("POSTGRES_PASSWORD", &self.password).process_group(0);
        command.stdin(Stdio::null()).stdout(said.try_clone().unwrap()).stderr(said);
        self.running = Some(command.spawn().unwrap());
        let port = self.port.to_string();
        self.waits_until("it answers", || {
            let asked = self.command("pg_isready").args(["-q", "-h", "127.0.0.1", "-p", &port]).status();
            asked.unwrap().success()
        });
    }

    /// As the agent stops it (`INT`), and what is left of its container is gone with it.
    fn stops(&mut self) {
        let Some(mut running) = self.running.take() else { return };
        let id = running.id().to_string();
        let kill =
            |words: [&str; 3]| Command::new("kill").args(words).stderr(Stdio::null()).status().unwrap();
        kill(["-INT", "--", &id]);
        running.wait().unwrap();
        kill(["-KILL", "--", &format!("-{id}")]);
    }

    fn said_in(&self) -> PathBuf {
        self.folder.path().join("said")
    }

    /// All that the service printed.
    fn said(&self) -> String {
        std::fs::read_to_string(self.said_in()).unwrap()
    }

    fn waits_until(&self, what: &str, is_so: impl Fn() -> bool) {
        let began = Instant::now();
        while !is_so() {
            assert!(began.elapsed() < PATIENCE, "not {what} in {PATIENCE:?}: {}", self.said());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Over the network, as a linked project with that password.
    fn signs_in(&self, password: &str, sql: &str) -> Output {
        let words =
            ["-XqAtw", "-v", "ON_ERROR_STOP=1", "-h", "127.0.0.1", "-U", "weft", "-d", "neondb", "-c"];
        self.command("psql").args(words).arg(sql).env("PGPASSWORD", password).output().unwrap()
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
        // Without `start.sh`, so nothing sets it back.
        service.starts(&["docker-entrypoint.sh", "postgres", "-c", "hba_file=/etc/weft/pg_hba.conf"]);
        service.app(change);
        assert!(!service.lets_in(), "{change}");
        service.stops();
        service.starts(template().command);
        service.waits_until(change, || service.lets_in());
    }
    service.is_as_it_was();
}

/// The app has the role's row until its transaction ends, by itself or because the app was unlinked.
#[test]
fn a_password_is_set_back_once_the_transaction_a_linked_app_left_open_has_ended() {
    let service = Served::started();
    for end in ["COMMIT;\n", ""] {
        let tries = || service.said().matches("canceling statement due to statement timeout").count();
        let before = tries();
        let mut held = loop {
            let held = holds(&service);
            // Set back between the two statements: then nothing is left to wait for.
            if !service.lets_in() {
                break held;
            }
            ends(held, "");
        };
        service.waits_until("tried twice", || tries() >= before + 2);
        assert!(!service.lets_in());
        held.stdin.as_mut().unwrap().write_all(end.as_bytes()).unwrap();
        ends(held, end);
        service.waits_until("set back", || service.lets_in());
    }
    service.is_as_it_was();
}

/// Its parent is Postgres, which takes a child that ends with an error for a crash of its own. So does a shell that cannot
/// start one more program.
#[test]
fn postgres_goes_on_when_what_sets_the_password_back_ends_with_an_error() {
    let service = Served::started_with("echo \"gone: $$.\"; exit 2");
    let gone = || Some(service.said().split_once("gone: ")?.1.split_once('.')?.0.to_owned());
    service.waits_until("gone", || gone().is_some());
    let id = gone().unwrap();
    let is_there =
        || Command::new("kill").args(["-0", &id]).stderr(Stdio::null()).status().unwrap().success();
    // From then on Postgres knows how it ended, and takes no connection before it has done what it does about that.
    service.waits_until("taken note of", || !is_there());
    service.is_as_it_was();
}

/// A session of the app's that changed the password, and has a second change of it open.
fn holds(service: &Served) -> Child {
    let mut command = service.command("psql");
    command.args(["-XqAtw", "-h", "127.0.0.1", "-U", "weft", "-d", "neondb"]);
    command.env("PGPASSWORD", &service.password).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut held = command.spawn().unwrap();
    let sql = "ALTER ROLE weft PASSWORD 'theirs'; BEGIN; ALTER ROLE weft PASSWORD 'again'; SELECT 'held';\n";
    held.stdin.as_mut().unwrap().write_all(sql.as_bytes()).unwrap();
    let mut said = String::new();
    BufReader::new(held.stdout.as_mut().unwrap()).read_line(&mut said).unwrap();
    assert_eq!(said, "held\n");
    held
}

/// Lets it end by itself where it was told how to, and kills it where it was not.
fn ends(mut held: Child, told: &str) {
    if told.is_empty() {
        held.kill().unwrap();
    }
    drop(held.stdin.take());
    held.wait().unwrap();
}
