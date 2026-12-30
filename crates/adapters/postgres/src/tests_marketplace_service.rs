//! The catalog's Postgres, its own first start, dump and restore run on a real one: what a linked app may change with the
//! role it signs in as never stops the next backup or restore, and a restore changes nothing but the data.
//!
//! The scripts run word for word but for their names, as every test has a role and a database of its own on one server,
//! whose superuser is not called `postgres`.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Output, Stdio};
use std::str::FromStr;

use sqlx::postgres::PgConnectOptions;
use weft_domain::marketplace::{Dumps, Pattern, RestoreBy, RuntimeSpec, catalog_entries, filled};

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
        let options = "PGOPTIONS=-c local_preload_libraries= -c role=none -c idle_session_timeout=0 \
            -c client_encoding=UTF8 -c DateStyle=ISO -c IntervalStyle=postgres -c TimeZone=UTC -c extra_float_digits=1";
        let user = self.server.get_username();
        let psql = ["env", options, "psql", "-XqAt", "-v", "ON_ERROR_STOP=1", "-U", user, "-d", database];
        self.succeeds(&[&psql[..], &["-c", sql]].concat())
    }

    /// Runs a command of the template on the dump.
    fn runs(&self, command: &[Pattern]) {
        let words = self.words(command);
        self.succeeds(&words.iter().map(String::as_str).collect::<Vec<_>>());
    }

    fn words(&self, command: &[Pattern]) -> Vec<String> {
        let words = filled(command, &self.path("dump")).unwrap();
        let ours = words.iter().map(|word| match word.strip_prefix("/etc/weft/") {
            Some(file) => self.path(file),
            // The dump's own path stays as it is.
            None if word.contains(&self.path("dump")) => word.clone(),
            None => self.named(word),
        });
        ours.collect()
    }

    fn restores(&self) -> Command {
        let RestoreBy::Run(restore) = dumps().restore else { panic!("in the running service") };
        let words = self.words(restore);
        self.command(&words.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// The databases there are of this service.
    fn databases(&self) -> String {
        let all = format!("SELECT datname FROM pg_database WHERE datname LIKE '{}%' ORDER BY 1", self.role);
        self.admin("postgres", &all)
    }

    fn is_backed_up(&self) {
        self.runs(dumps().write);
    }

    /// Loses its rows and gets them back, with nothing left beside the database.
    fn is_restored(&self) {
        self.admin(&self.database(), "DELETE FROM kept");
        self.is_replaced();
        assert_eq!(self.admin(&self.database(), "SELECT count(*) FROM kept"), "100");
        assert_eq!(self.databases(), self.database());
    }

    fn is_replaced(&self) {
        let out = self.restores().output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    /// All that Postgres knows to write of the database but its rows: its own settings, rights, limits and comment, and
    /// everything in it.
    fn described(&self) -> Vec<String> {
        let (user, database) = (self.server.get_username(), self.database());
        let options = "PGOPTIONS=-c local_preload_libraries= -c role=none -c idle_session_timeout=0";
        let words = ["env", options, "pg_dump", "--create", "--schema-only", "-U", user, &database];
        // Newer releases of `pg_dump` put a random word in two lines, so that no dump can end them.
        let random = |line: &&str| !line.starts_with("\\restrict") && !line.starts_with("\\unrestrict");
        self.succeeds(&words).lines().filter(random).map(str::to_owned).collect()
    }
}

/// The app sets every setting it may, for itself and for the database, and those to harmful values that end a session at
/// once, or show only in what the data holds: a letter outside Latin-1, an array with a NULL, a view over a view. None of
/// them is in the session that dumps. The one that restores fills `seen`: it has those that only say how a value is
/// written, and of what Postgres calls formatting no other than these three is left out.
#[test]
fn no_setting_of_a_linked_app_reaches_the_session_that_dumps_or_restores() {
    let service = Service::started();
    let sql = "CREATE TABLE word AS SELECT 'żółw 🐢' AS it, ARRAY['x', NULL, 'NULL'] AS texts, ARRAY[1, NULL] AS numbers;
        CREATE VIEW words AS SELECT it FROM word; CREATE MATERIALIZED VIEW filled AS SELECT it FROM words;
        CREATE MATERIALIZED VIEW seen AS SELECT name FROM pg_settings WHERE source IN ('database', 'user')";
    service.app(&service.database(), sql);
    let every = "
        SELECT format('ALTER %s SET %I FROM CURRENT', whose, name)
            FROM pg_settings, (VALUES ('ROLE weft'), ('DATABASE neondb')) AS all_of (whose)
            WHERE context = 'user' AND name NOT IN ('transaction_deferrable', 'transaction_isolation') \\gexec
        SELECT format('ALTER %s SET %s', whose, harm)
            FROM (VALUES ('ROLE weft'), ('DATABASE neondb'), ('ROLE weft IN DATABASE neondb')) AS all_of (whose), (VALUES
                ('client_encoding = LATIN1'), ('array_nulls = off'), ('idle_session_timeout = 1'),
                ('restrict_nonsystem_relation_kind = view')) AS those (harm) \\gexec";
    let file = service.path("every.sql");
    std::fs::write(&file, service.named(every)).unwrap();
    let psql = ["psql", "-Xq", "-v", "ON_ERROR_STOP=1", "-U", &service.role, "-d", "postgres", "-f", &file];
    service.succeeds(&psql);

    let dumps = service.named("weft_dump");
    let of_the_database = "SELECT name FROM pg_settings WHERE source = 'database'";
    let psql = ["psql", "-XqAt", "-U", &dumps, "-d", &service.database(), "-c", of_the_database];
    assert_eq!(service.succeeds(&psql), "", "in the session that dumps");
    service.is_backed_up();
    service.is_restored();
    let seen = service.admin(&service.database(), "SELECT name FROM seen ORDER BY name");
    let written =
        "SELECT name FROM pg_settings WHERE context = 'user' AND (name IN ('bytea_output', 'xmlbinary')
        OR category LIKE '%Locale and Formatting'
            AND name NOT IN ('client_encoding', 'icu_validation_level', 'lc_monetary')) ORDER BY name";
    assert_eq!(seen, service.admin("postgres", written), "in the session that restores");
    let word = service.admin(&service.database(), "SELECT word.*, filled.it FROM word, filled");
    assert_eq!(word, "żółw 🐢|{x,NULL,\"NULL\"}|{1,NULL}|żółw 🐢");
}

/// What the app may set or say of its database, beside what is in it.
const OF_THE_DATABASE: &str = r#"
    ALTER ROLE weft SET search_path = 'theirs';
    ALTER ROLE weft SET timezone = 'Pacific/Auckland';
    ALTER ROLE weft SET xmlbinary = 'hex';
    ALTER DATABASE neondb SET search_path = app, "$user", public;
    ALTER DATABASE neondb SET timezone = 'America/New_York';
    ALTER DATABASE neondb SET datestyle = 'SQL, DMY';
    ALTER DATABASE neondb SET extra_float_digits = -10;
    ALTER DATABASE neondb SET default_text_search_config = 'app.plain';
    ALTER ROLE weft IN DATABASE neondb SET intervalstyle = 'sql_standard';
    ALTER ROLE weft IN DATABASE neondb SET bytea_output = 'escape';
    ALTER ROLE weft IN DATABASE neondb SET search_path = app, "it's", public;
    COMMENT ON DATABASE neondb IS 'the app''s own';
    REVOKE ALL ON DATABASE neondb FROM PUBLIC;
    REVOKE TEMPORARY ON DATABASE neondb FROM weft;
    GRANT CONNECT ON DATABASE neondb TO pg_monitor WITH GRANT OPTION;
    ALTER DATABASE neondb CONNECTION LIMIT 50 IS_TEMPLATE true;"#;

/// Values that are read or written in another way under another setting.
const VALUES: &str = r"
    CREATE FUNCTION app.day(timestamptz) RETURNS text IMMUTABLE LANGUAGE sql RETURN $1::date::text;
    CREATE TABLE app.said (at timestamptz, day date, long interval, much float8, bytes bytea, price money,
        days daterange, local text GENERATED ALWAYS AS (app.day(at)) STORED);
    INSERT INTO app.said (at, day, long, much, bytes, price, days) VALUES
        ('2026-01-01 11:30+00', '2026-02-01', '-1 day +02:03:04', 0.1::float8 + 0.2, '\x00ff', 1234.5,
            '[2026-02-01,2026-03-04)'),
        ('0044-03-15 12:00+00 BC', '12026-02-03', '-1 year -2 mons +3 days', '-Infinity', 'a', -0.01, 'empty');
    CREATE MATERIALIZED VIEW app.shaped AS SELECT at::date::text AS day, at::text, days::text, long::text, much::text,
        bytes::text, app.day(at) AS local, to_tsvector('the turtles')::text AS words,
        xmlelement(name it, bytes)::text AS xml FROM app.said;
    CREATE UNIQUE INDEX ON app.shaped (at);
    CREATE MATERIALIZED VIEW app.unfilled AS SELECT 1 AS one WITH NO DATA;";

/// Only what is in the database is the dump's. The rest, and what a materialized view makes of a value in the app's own
/// session, is after a restore as it was before it.
#[test]
fn a_restore_changes_nothing_of_a_database_but_its_data() {
    let service = Service::started();
    // Before the session that uses it: Postgres looks for the one a setting names when a session begins.
    let plain = "CREATE SCHEMA app; CREATE TEXT SEARCH CONFIGURATION app.plain (COPY = pg_catalog.simple)";
    service.app(&service.database(), plain);
    service.app("postgres", &service.named(OF_THE_DATABASE));
    service.app(&service.database(), VALUES);
    let rows = "SELECT * FROM app.said ORDER BY at; SELECT * FROM app.shaped ORDER BY at";
    let held = service.admin(&service.database(), rows);
    // Each is there only where one of the settings above had its effect.
    for shaped in ["02/01/2026", "'the':1", r"\000\377", "00FF", "|0.3|", "-1 +2:03:04"] {
        assert!(held.contains(shaped), "{shaped}: {held}");
    }
    let described = service.described();
    service.is_backed_up();
    // Again, as nothing the first one carried over may stop the next.
    for time in ["first", "second"] {
        service.is_restored();
        assert_eq!(service.admin(&service.database(), rows), held, "after the {time}");
        assert_eq!(service.described(), described, "after the {time}");
    }
}

/// The settings a restore gives its own session go with it, also where no database is left to take the app's from.
#[test]
fn a_database_that_a_linked_app_dropped_comes_back_with_no_setting_of_the_restore() {
    let service = Service::started();
    service.is_backed_up();
    service.app("postgres", &service.named("DROP DATABASE neondb"));
    service.is_replaced();
    assert_eq!(service.admin(&service.database(), "SELECT count(*) FROM kept"), "100");
    let set =
        "SELECT count(*) FROM pg_db_role_setting, pg_database WHERE setdatabase = oid AND datname = 'neondb'";
    assert_eq!(service.admin("postgres", &service.named(set)), "0");
}

#[test]
fn no_setting_a_linked_app_may_change_stops_its_backup_or_restore() {
    for change in [
        "ALTER DATABASE neondb IS_TEMPLATE true",
        "ALTER ROLE weft SET default_transaction_read_only = on",
        "ALTER ROLE weft SET local_preload_libraries = 'none-such'",
        "ALTER DATABASE neondb SET local_preload_libraries = 'none-such'",
        "ALTER DATABASE neondb SET role = 'pg_read_all_data'",
        "ALTER DATABASE neondb SET session_authorization = 'weft'",
        "ALTER DATABASE neondb SET transaction_read_only = on",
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
        "SELECT lo_from_bytea(4711, 'kept'); REVOKE ALL ON LARGE OBJECT 4711 FROM weft",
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

#[path = "tests_marketplace_password.rs"]
mod password;
#[path = "tests_marketplace_restore.rs"]
mod restore;
#[path = "tests_marketplace_served.rs"]
mod served;
#[path = "tests_marketplace_shut.rs"]
mod shut;
