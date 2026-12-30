//! The catalog's Postgres as a service runs it: a linked app that changes the password every linked project signs in with
//! does not keep the others out (decision 2377, `specs/tla/ServicePassword.tla`).

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Stdio};

use super::template;
use served::{ENTRYPOINT, OVER_THE_NETWORK, Served, kill};

/// The service without `start.sh`, so nothing sets the password back.
const ALONE: [&str; 4] = ["docker-entrypoint.sh", "postgres", "-c", "hba_file=/etc/weft/pg_hba.conf"];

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

/// The first start's own server answers on the container's socket, and is stopped at any moment.
#[test]
fn the_first_look_waits_for_the_server_that_stays() {
    let stop = "pg_ctl --mode=fast";
    assert!(ENTRYPOINT.contains(stop));
    let holds = ENTRYPOINT.replace(stop, &format!("sleep 3; {stop}"));
    let service = Served::started_with("echo looked; sleep 1", &holds);
    service.waits_until("looked", || service.looks() > 0);
    let said = service.said();
    let (before, _) = said.split_once("the first start is over").unwrap();
    assert!(!before.contains("looked"), "{said}");
}

/// Only what an app did ends sessions. A try whose connection is cut off, as by a Postgres that stops or repairs itself,
/// says nothing of an app.
#[test]
fn the_look_after_a_try_that_was_cut_off_ends_no_session() {
    let mut service = Served::started();
    let keeps = service.folder.path().join("keep-password.sh");
    let patient = std::fs::read_to_string(&keeps).unwrap().replace("'10s'", "'0'");
    std::fs::write(&keeps, patient).unwrap();
    service.stops();
    service.starts(&ALONE);
    let mut app =
        service.session(OVER_THE_NETWORK).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    assert_eq!(told(&mut app, "SELECT 'here';\n"), "here\n");
    let mut held = holds(&service, &[]);
    let looks = service.looks();
    let mut loops = service.runs(&["sh", "/etc/weft/keep-password.sh"]);
    // Only the try waits for the transaction that has the role's row.
    let cut =
        "SELECT pg_terminate_backend(pid) FROM pg_locks WHERE locktype = 'transactionid' AND NOT granted";
    service.waits_until("cut off", || service.admin(cut) == "t");
    service.waits_until("looked", || service.looks() > looks);
    held.kill().unwrap();
    held.wait().unwrap();
    service.waits_until("set back", || service.lets_in());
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
    let service = Served::started_with("echo \"gone: $$.\"; exit 2", ENTRYPOINT).filled();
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

#[path = "tests_marketplace_served.rs"]
mod served;
