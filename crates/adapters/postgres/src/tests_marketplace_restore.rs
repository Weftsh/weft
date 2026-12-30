//! The catalog's Postgres while it is restored from a dump that somebody changed, and after a restore that was stopped:
//! what `RestoreBy::Run` promises the agent.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::process::Stdio;
use std::time::Duration;

use weft_domain::marketplace::NOTHING_TO_RESTORE;
use weft_testkit::time_that_ran::Limit;

use super::Service;

/// As the agent does it after a restore that did not end well.
fn tidies(service: &Service) {
    std::fs::remove_file(service.path("dump")).unwrap();
    let tidied = service.restores().output().unwrap();
    let said = String::from_utf8_lossy(&tidied.stderr).into_owned();
    assert_eq!(
        (tidied.status.code(), said.trim_end()),
        (Some(NOTHING_TO_RESTORE), "There is no dump to restore.")
    );
    assert_eq!(service.databases(), service.database());
}

#[test]
fn a_dump_that_runs_a_program_on_the_server_fails_and_leaves_what_was_there() {
    let service = Service::started();
    let ran = service.path("ran");
    let harm = format!("COPY kept FROM PROGRAM 'touch {ran}';");
    // Longer than what takes its place in the dump, where the length of each statement is said.
    let sql = format!("COMMENT ON TABLE public.kept IS '{}'", "x".repeat(harm.len()));
    service.app(&service.database(), &sql);
    service.is_backed_up();
    let whole = format!("{sql};\n");
    let mut dump = std::fs::read(service.path("dump")).unwrap();
    let at =
        dump.windows(whole.len()).position(|some| some == whole.as_bytes()).expect("in the dump as text");
    let harm = format!("{harm:<width$}", width = whole.len());
    dump[at..at + whole.len()].copy_from_slice(harm.as_bytes());
    std::fs::write(service.path("dump"), dump).unwrap();
    service.app(&service.database(), "CREATE TABLE since ()");

    let out = service.restores().output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !out.status.success() && said.contains("permission denied to COPY to or from an external program"),
        "{said}"
    );
    assert!(!std::path::Path::new(&ran).exists());
    assert_eq!(service.databases(), service.database());
    service.app(&service.database(), "SELECT * FROM since, kept");
}

#[test]
fn what_a_restore_that_was_killed_left_is_removed_where_there_is_no_dump_and_apps_come_in_again() {
    let service = Service::started();
    let slow = "CREATE FUNCTION slow() RETURNS int LANGUAGE plpgsql AS
        'BEGIN IF current_database() LIKE ''%_new'' THEN LOOP PERFORM pg_sleep(0.05); END LOOP; END IF; RETURN 1; END';
        CREATE MATERIALIZED VIEW late AS SELECT slow()";
    service.app(&service.database(), slow);
    service.is_backed_up();
    let mut restore = service.restores();
    let mut restore = restore.process_group(0).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let limit = Limit::of(Duration::from_secs(20));
    let sleeps = format!(
        "SELECT count(*) FROM pg_stat_activity WHERE query LIKE 'REFRESH%' AND usename = '{}'",
        service.role
    );
    while service.admin("postgres", &sleeps) == "0" {
        assert!(!limit.is_over(), "it does not come that far");
    }
    // All of it at once, as a command's cgroup goes. Postgres itself goes on.
    service.succeeds(&["kill", "-9", "--", &format!("-{}", restore.id())]);
    restore.wait().unwrap();
    assert_ne!(service.databases(), service.database(), "the half that was restored");
    // As where it was killed between its last two steps.
    service.admin("postgres", &service.named("ALTER DATABASE neondb ALLOW_CONNECTIONS false"));
    tidies(&service);
    service.app(&service.database(), "SELECT * FROM kept, late");
    // The agent may not have heard that it was done.
    std::fs::write(service.path("dump"), "").unwrap();
    tidies(&service);
}

#[test]
fn a_connection_of_an_app_ends_as_the_restored_data_takes_the_place_of_the_old_and_a_new_one_finds_it() {
    let service = Service::started();
    service.is_backed_up();
    service.app(&service.database(), "CREATE TABLE since (); DELETE FROM kept");
    let database = service.database();
    let app = ["psql", "-XqAt", "-v", "ON_ERROR_STOP=1", "-U", &service.role, "-d", &database];
    let mut app = service
        .command(&app)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let (mut asks, mut answers) = (app.stdin.take().unwrap(), BufReader::new(app.stdout.take().unwrap()));
    let mut answer = String::new();
    asks.write_all(b"SELECT count(*) FROM kept;\n").unwrap();
    answers.read_line(&mut answer).unwrap();
    assert_eq!(answer, "0\n");
    service.is_replaced();
    asks.write_all(b"SELECT count(*) FROM kept;\n").unwrap();
    drop(asks);
    assert!(!app.wait().unwrap().success(), "its connection is gone");
    assert_eq!(service.admin(&database, "SELECT count(*), to_regclass('since') IS NULL FROM kept"), "100|t");
}
