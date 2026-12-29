//! The catalog's Postgres, its own first start, dump and restore run on a real one: what a linked app may change with the
//! role it signs in as never stops the next backup or restore.
//!
//! The scripts run word for word but for their names, as every test has a role and a database of its own on one server,
//! whose superuser is not called `postgres`.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Output, Stdio};
use std::str::FromStr;

use sqlx::postgres::PgConnectOptions;
use weft_domain::marketplace::{Dumps, Pattern, Restore, RuntimeSpec, catalog_entries, filled};

struct Service {
    server: PgConnectOptions,
    role: String,
    folder: weft_testkit::TempDir,
}

fn template() -> &'static RuntimeSpec {
    let neon = catalog_entries().iter().find(|entry| entry.id.as_str() == "neon").unwrap();
    neon.runtime.as_ref().unwrap()
}

fn dumps() -> &'static Dumps {
    template().dumps.as_ref().unwrap()
}

impl Service {
    /// One whose first start is over, with a hundred rows in `kept`.
    fn started() -> Self {
        let url = std::env::var("WEFT_TEST_DATABASE_URL")
            .expect("tools/factory/gates.sh --database <command> starts a Postgres");
        let role = format!("svc_{}", weft_testkit::real::random_hex(8));
        let folder = weft_testkit::TempDir::new("service");
        let this = Self { server: PgConnectOptions::from_str(&url).unwrap(), role, folder };
        for file in template().files {
            let name = file.path.rsplit_once('/').unwrap().1;
            std::fs::write(this.folder.path().join(name), this.named(file.contents)).unwrap();
        }
        this.succeeds(&["sh", &this.path("weft.sh")]);
        this.app(&this.database(), "CREATE TABLE kept AS SELECT generate_series(1, 100) AS id");
        this
    }

    fn database(&self) -> String {
        format!("{}_db", self.role)
    }

    fn path(&self, name: &str) -> String {
        self.folder.path().join(name).display().to_string()
    }

    /// `text` of the template with this service's names. The server's superuser keeps the password it has.
    fn named(&self, text: &str) -> String {
        text.replace("ALTER ROLE postgres PASSWORD NULL;", "")
            .replace("weft", &self.role)
            .replace("neondb", &self.database())
            .replace("--username=postgres", &format!("--username={}", self.server.get_username()))
    }

    fn command(&self, words: &[&str]) -> Command {
        let (program, rest) = words.split_first().unwrap();
        let mut command = Command::new(program);
        command.args(rest).env("PGHOST", self.server.get_host());
        command.env("PGPORT", self.server.get_port().to_string());
        command.env("POSTGRES_PASSWORD", "secret").env("PGDATA", self.folder.path());
        // A restore that waits for a lock fails, where it would wait for ever.
        command.env("PGOPTIONS", "-c lock_timeout=20s");
        command
    }

    fn output(&self, words: &[&str]) -> Output {
        self.command(words).output().unwrap()
    }

    fn succeeds(&self, words: &[&str]) -> String {
        let out = self.output(words);
        assert!(out.status.success(), "{words:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    /// As the linked app does it, in `database`.
    fn app(&self, database: &str, sql: &str) {
        self.succeeds(&[
            "psql",
            "-XqAt",
            "-v",
            "ON_ERROR_STOP=1",
            "-U",
            &self.role,
            "-d",
            database,
            "-c",
            sql,
        ]);
    }

    /// As the server's superuser, whatever the app has set for its database.
    fn admin(&self, database: &str, sql: &str) -> String {
        let options = "PGOPTIONS=-c local_preload_libraries= -c role=none";
        let user = self.server.get_username();
        let psql = ["env", options, "psql", "-XqAt", "-v", "ON_ERROR_STOP=1", "-U", user, "-d", database];
        self.succeeds(&[&psql[..], &["-c", sql]].concat())
    }

    /// Runs a command of the template on the dump.
    fn runs(&self, command: &[Pattern]) {
        let words = filled(command, &self.path("dump")).unwrap();
        let words: Vec<_> = words
            .iter()
            .map(|word| match word.strip_prefix("/etc/weft/") {
                Some(file) => self.path(file),
                // The dump's own path stays as it is.
                None if word.contains(&self.path("dump")) => word.clone(),
                None => self.named(word),
            })
            .collect();
        self.succeeds(&words.iter().map(String::as_str).collect::<Vec<_>>());
    }

    fn is_backed_up(&self) {
        self.runs(dumps().write);
    }

    /// Loses its rows and gets them back, with nothing left beside the database.
    fn is_restored(&self) {
        self.admin(&self.database(), "DELETE FROM kept");
        let Restore::Run(restore) = dumps().restore else { panic!("in the running service") };
        self.runs(restore);
        assert_eq!(self.admin(&self.database(), "SELECT count(*) FROM kept"), "100");
        let beside = format!("SELECT count(*) FROM pg_database WHERE datname LIKE '{}%'", self.role);
        assert_eq!(self.admin("postgres", &beside), "1");
    }
}

#[test]
fn no_setting_a_linked_app_may_change_stops_its_backup_or_restore() {
    for change in [
        "ALTER DATABASE neondb IS_TEMPLATE true",
        "ALTER ROLE weft SET default_transaction_read_only = on",
        "ALTER ROLE weft SET local_preload_libraries = 'none-such'",
        "ALTER DATABASE neondb SET local_preload_libraries = 'none-such'",
        "ALTER DATABASE neondb SET role = 'pg_read_all_data'",
    ] {
        println!("{change}");
        let service = Service::started();
        service.app("postgres", &service.named(change));
        service.is_backed_up();
        service.is_restored();
    }
}

#[test]
fn a_table_that_hides_rows_from_its_own_owner_is_backed_up_whole_and_restored() {
    for change in [
        "ALTER TABLE kept ENABLE ROW LEVEL SECURITY; ALTER TABLE kept FORCE ROW LEVEL SECURITY;
         CREATE POLICY few ON kept USING (id <= 10); CREATE MATERIALIZED VIEW seen AS SELECT * FROM kept",
        "REVOKE ALL ON kept FROM weft",
    ] {
        println!("{change}");
        let service = Service::started();
        service.app(&service.database(), &service.named(change));
        service.is_backed_up();
        service.is_restored();
    }
}

/// It holds the database's row in the catalog, which the swap has to change.
#[test]
fn a_transaction_a_linked_app_left_open_does_not_hold_up_a_restore() {
    let service = Service::started();
    service.is_backed_up();
    let mut held = service
        .command(&["psql", "-XqAt", "-U", &service.role, "-d", "postgres"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let sql = "BEGIN; ALTER DATABASE neondb CONNECTION LIMIT 50; SELECT 'held';\n";
    held.stdin.as_mut().unwrap().write_all(service.named(sql).as_bytes()).unwrap();
    let mut said = String::new();
    BufReader::new(held.stdout.as_mut().unwrap()).read_line(&mut said).unwrap();
    assert_eq!(said, "held\n");
    service.is_restored();
    held.kill().unwrap();
    held.wait().unwrap();
}

/// The role that dumps reads past every policy, so it is not the app's to use or to change.
#[test]
fn a_linked_app_cannot_become_or_change_the_role_that_dumps() {
    let service = Service::started();
    for sql in ["SET ROLE weft_dump", "ALTER ROLE weft_dump PASSWORD 'x'", "GRANT weft_dump TO weft"] {
        let sql = service.named(sql);
        let out = service.output(&["psql", "-Xq", "-U", &service.role, "-d", "postgres", "-c", &sql]);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!out.status.success() && said.contains("permission denied"), "{sql}: {said}");
    }
}
