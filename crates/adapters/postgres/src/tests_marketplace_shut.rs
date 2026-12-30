//! The catalog's Postgres as a service runs it: a linked app that shuts the database, or sets what spoils every session,
//! does not keep the other linked projects out (decision 2379, `specs/tla/ServiceShut.tla`).

use std::io::Write;
use std::process::{Child, Stdio};

use super::served::{OVER_THE_NETWORK, Served, kill, told};
use super::{dumps, template};
use weft_domain::marketplace::filled;

/// The service without `start.sh`, so nothing undoes what an app did.
const ALONE: [&str; 4] = ["docker-entrypoint.sh", "postgres", "-c", "hba_file=/etc/weft/pg_hba.conf"];
const LOOP: [&str; 2] = ["sh", "/etc/weft/keep-password.sh"];

/// What a linked app may do that keeps every other one from signing in, working and writing.
const HARM: [&str; 11] = [
    "ALTER DATABASE neondb CONNECTION LIMIT 0",
    "REVOKE CONNECT ON DATABASE neondb FROM PUBLIC, weft",
    "ALTER ROLE weft SET local_preload_libraries = 'nope'",
    "ALTER ROLE weft IN DATABASE neondb SET local_preload_libraries = 'nope'",
    "ALTER DATABASE neondb SET local_preload_libraries = 'nope'",
    "ALTER ROLE weft SET default_transaction_read_only = on",
    "ALTER ROLE weft SET statement_timeout = 1",
    "ALTER DATABASE neondb SET statement_timeout = 1",
    "ALTER ROLE weft SET idle_session_timeout = 1",
    "ALTER DATABASE neondb SET idle_in_transaction_session_timeout = 1",
    "ALTER DATABASE neondb ALLOW_CONNECTIONS false",
];

/// All that is set for the role or the database.
const SET: &str = "SELECT setdatabase = 0, setrole = 0, unnest(setconfig) FROM pg_db_role_setting
    WHERE setrole = 0 OR setrole = 'weft'::regrole ORDER BY 1, 2, 3";
const DOOR: &str = "SELECT datallowconn, datconnlimit, has_database_privilege('weft', oid, 'CONNECT')
    FROM pg_database WHERE datname = 'neondb'";

/// Whether another linked project signs in with its `DATABASE_URL`, takes its time, in a transaction too, and writes.
fn works(service: &Served) -> bool {
    let does = [
        "SELECT pg_sleep(0.05)",
        "\\! sleep 0.1",
        "BEGIN",
        "\\! sleep 0.1",
        "CREATE TABLE written ()",
        "DROP TABLE written",
        "COMMIT",
    ];
    let mut session = service.session(OVER_THE_NETWORK);
    session.args(does.iter().flat_map(|it| ["-c", it])).output().unwrap().status.success()
}

/// From another database, as nobody can say of the one they are in that it takes no connections.
fn does(service: &Served, harm: &str) {
    let mut app = service.session(OVER_THE_NETWORK);
    assert!(app.args(["-d", "postgres", "-c", harm]).status().unwrap().success(), "{harm}");
}

fn asks(service: &Served, options: &str) -> Child {
    let mut session = service.session(OVER_THE_NETWORK);
    session.env("PGOPTIONS", options).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap()
}

#[test]
fn what_a_linked_app_did_to_the_database_or_its_role_is_undone_when_the_service_starts() {
    let mut service = Served::started();
    for harm in HARM {
        service.stops();
        service.starts(&ALONE);
        does(&service, harm);
        assert!(!works(&service), "it does no harm: {harm}");
        service.stops();
        service.starts(template().command);
        service.waits_until(harm, || works(&service));
        assert_eq!((service.admin(DOOR).as_str(), service.admin(SET).as_str()), ("t|-1|t", ""), "{harm}");
    }
    service.is_as_it_was();
}

/// Waits until the loop has written after `before` was kept, and has looked once more since.
fn is_undone(service: &Served, before: &str) {
    service.waits_until("undone", || service.kept() != before);
    looks_again(service, 1);
}

fn looks_again(service: &Served, times: usize) {
    let looks = service.looks();
    service.waits_until("looked again", || service.looks() >= looks + times);
}

/// The app has a session that calls itself a restore and holds a lock, which is no restore.
#[test]
fn what_a_linked_app_did_to_the_database_or_its_role_is_undone_while_the_service_runs() {
    let service = Served::started();
    for harm in HARM {
        let before = service.kept();
        let mut poses = service.session(OVER_THE_NETWORK);
        poses.env("PGAPPNAME", "neondb_restore").stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut poses = poses.spawn().unwrap();
        assert_eq!(told(&mut poses, "SELECT 1 FROM pg_advisory_lock(1);\n"), "1\n");
        does(&service, harm);
        is_undone(&service, &before);
        assert!(works(&service), "{harm}");
        assert_eq!((service.admin(DOOR).as_str(), service.admin(SET).as_str()), ("t|-1|t", ""), "{harm}");
        drop(poses.stdin.take());
        poses.wait().unwrap();
    }
    service.is_as_it_was();
}

#[test]
fn settings_that_only_say_how_a_value_is_written_and_the_search_path_stay_and_all_others_go() {
    let service = Served::started();
    let before = service.kept();
    let wholes = ["ROLE weft", "ROLE weft IN DATABASE neondb", "DATABASE neondb"];
    let all = |settings: &[&str]| {
        let each =
            wholes.iter().flat_map(|whose| settings.iter().map(move |it| format!("ALTER {whose} SET {it}")));
        // The settings of PL/pgSQL are there once it is used.
        service.app(&format!("DO 'BEGIN END'; {}", each.collect::<Vec<_>>().join("; ")));
    };
    all(&[
        "search_path = app, \"it's=\", public",
        "timezone = 'Pacific/Auckland'",
        "datestyle = 'SQL, DMY'",
        "intervalstyle = 'sql_standard'",
        "bytea_output = 'escape'",
        "default_text_search_config = 'simple'",
        "extra_float_digits = 0",
        "lc_numeric = 'C'",
        "lc_time = 'C'",
        "timezone_abbreviations = 'India'",
        "xmlbinary = 'hex'",
    ]);
    let stays = service.admin(SET);
    assert_eq!(stays.lines().count(), 33, "{stays}");
    looks_again(&service, 3);
    assert_eq!(service.kept(), before, "nothing was undone");
    all(&["work_mem = '8MB'", "plpgsql.extra_warnings = 'shadowed_variables'", "role = 'weft'"]);
    is_undone(&service, &before);
    assert_eq!(service.admin(SET), stays);
    service.is_as_it_was();
}

/// Postgres lets `weft` set some that it then refuses to reset, `transaction_read_only` for one. None may keep the password
/// and the door from being set back, so here is each that may be set, in each place, and two that `pg_settings` leaves out.
/// `transaction_deferrable` may not: Postgres takes it only before a transaction's first query, which `ALTER` comes after.
#[test]
fn no_setting_a_linked_app_can_make_keeps_the_rest_from_being_undone() {
    let service = Served::started();
    let every = "DO $$ DECLARE one text; BEGIN
            FOR one IN SELECT format('ALTER %s SET %s', whose, setting) FROM
                (VALUES ('ROLE weft'), ('ROLE weft IN DATABASE neondb'), ('DATABASE neondb')) AS places (whose),
                (SELECT format('%I FROM CURRENT', name) FROM pg_settings
                    WHERE context = 'user' AND name <> 'transaction_deferrable' UNION ALL VALUES
                    ('transaction_read_only = on'), ('seed = 0.5'), ('role = weft')) AS all_of (setting)
            LOOP EXECUTE one; END LOOP;
        END $$;
        ALTER DATABASE neondb CONNECTION LIMIT 0;
        ALTER ROLE weft PASSWORD 'theirs'";
    does(&service, every);
    service.waits_until("undone", || works(&service));
    looks_again(&service, 1);
    assert_eq!(service.admin(DOOR), "t|-1|t");
    let stay = "SELECT count(*), count(DISTINCT split_part(it, '=', 1)) FROM pg_db_role_setting, unnest(setconfig) AS it
        WHERE setrole = 0 OR setrole = 'weft'::regrole";
    assert_eq!(service.admin(stay), "33|11");
    service.is_as_it_was();
}

/// Also one that has read its settings and is not in Postgres's list yet, which `post_auth_delay` makes last.
#[test]
fn a_session_with_a_setting_that_was_taken_away_ends_and_no_other_does() {
    let mut service = Served::started();
    let shows = "SHOW default_transaction_read_only;\n";
    service.stops();
    service.starts(&ALONE);
    service.app("ALTER ROLE weft SET default_transaction_read_only = on");
    let mut has = asks(&service, "");
    assert_eq!(told(&mut has, shows), "on\n");
    let starts = asks(&service, "-c post_auth_delay=5");
    let starting =
        "SELECT count(*) FROM pg_locks WHERE classid = 'pg_database'::regclass AND mode = 'RowExclusiveLock'";
    service.waits_until("starting", || service.admin(starting) == "1");
    let (before, mut loops) = (service.kept(), service.runs(&LOOP));
    is_undone(&service, &before);
    for (mut session, which) in [(has, "listed"), (starts, "starting")] {
        let _ = session.stdin.take().unwrap().write_all(shows.as_bytes());
        assert!(!session.wait().unwrap().success(), "{which}");
    }
    let mut later = asks(&service, "");
    assert_eq!(told(&mut later, shows), "off\n");
    looks_again(&service, 3);
    assert_eq!(told(&mut later, shows), "off\n");
    drop(later.stdin.take());
    later.wait().unwrap();
    service.is_as_it_was();
    service.stops();
    loops.wait().unwrap();
}

#[test]
fn a_try_that_waits_for_a_transaction_an_app_left_open_is_tried_again_until_all_is_undone() {
    let mut service = Served::started();
    let keeps = service.folder.path().join("keep-password.sh");
    // Only the wait for what the app holds is cut short: a session that is told to end may take longer.
    let (all, some) =
        ("SET statement_timeout = '10s';\n", "SET statement_timeout = '10s'; SET lock_timeout = '1s';\n");
    let quick = std::fs::read_to_string(&keeps).unwrap().replace(all, some);
    assert!(quick.contains(some), "{quick}");
    std::fs::write(&keeps, quick).unwrap();
    for (did, holds) in [
        ("ALTER DATABASE neondb CONNECTION LIMIT 0", "ALTER DATABASE neondb CONNECTION LIMIT 5"),
        (
            "ALTER ROLE weft SET default_transaction_read_only = on",
            "ALTER ROLE weft SET default_transaction_read_only = off",
        ),
    ] {
        service.stops();
        service.starts(&ALONE);
        let mut held = asks(&service, "");
        assert_eq!(told(&mut held, &format!("{did}; BEGIN; {holds}; SELECT 'held';\n")), "held\n");
        let gave_up = || service.said().matches("\nERROR:  canceling statement due to lock timeout").count();
        let (before, mut loops) = (gave_up(), service.runs(&LOOP));
        service.waits_until(did, || works(&service));
        assert_eq!(gave_up(), before + 1, "the first try ended it, or a later one did not");
        assert_eq!(service.admin(SET), "");
        held.kill().unwrap();
        held.wait().unwrap();
        service.stops();
        loops.wait().unwrap();
    }
    service.starts(template().command);
    service.is_as_it_was();
}

/// The restore is held twice: while it reads the dump, and where it has shut the database to put the new one in its place.
#[test]
fn nothing_is_undone_while_a_restore_runs_and_all_is_once_it_ended_or_was_killed() {
    let service = Served::started();
    let path = |name: &str| service.folder.path().join(name);
    let holds = |at: &str| {
        let at = path(at).display().to_string();
        format!("touch {at}; while [ -e {at} ]; do sleep 0.05; done\n")
    };
    let mut script = std::fs::read_to_string(path("restore.sh")).unwrap();
    for (before, held) in [
        ("read_dump \"${views}d\"\n", holds("reads")),
        ("BEGIN;\nDELETE FROM", format!("\\! {}", holds("alone"))),
    ] {
        assert_eq!(script.matches(before).count(), 1, "{before}");
        script = script.replace(before, &format!("{held}{before}"));
    }
    std::fs::write(path("restore.sh"), script).unwrap();
    let dump = path("dump").display().to_string();
    let words = filled(dumps().write, &dump).unwrap();
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    assert!(service.runs(&words).wait().unwrap().success(), "{}", service.said());
    service.app("DELETE FROM kept WHERE id > 50");

    for (is_killed, rows) in [(true, "50"), (false, "100")] {
        // In a process group of its own, as one command of the agent's is in a cgroup of its own.
        let mut restore = service.runs(&["setsid", "sh", "/etc/weft/restore.sh", &dump]);
        service.waits_until("reading", || path("reads").exists());
        service
            .app("ALTER ROLE weft SET default_transaction_read_only = on; ALTER ROLE weft PASSWORD 'theirs'");
        let (theirs, set) = (service.kept(), service.admin(SET));
        for (at, door) in [("reads", "t|-1|t"), ("alone", "f|-1|t")] {
            service.waits_until(at, || path(at).exists());
            looks_again(&service, 3);
            assert_eq!(service.admin(DOOR), door, "while it {at}");
            assert_eq!((service.kept(), service.admin(SET).contains(&set)), (theirs.clone(), true), "{at}");
            if at == "reads" || !is_killed {
                std::fs::remove_file(path(at)).unwrap();
            }
        }
        if is_killed {
            assert!(kill("-KILL", &format!("-{}", restore.id())));
            std::fs::remove_file(path("alone")).unwrap();
        }
        assert_eq!(restore.wait().unwrap().success(), !is_killed, "{}", service.said());
        is_undone(&service, &theirs);
        assert!(works(&service), "{}", service.said());
        assert_eq!(service.app("SELECT count(*) FROM kept"), rows);
    }
    service.is_as_it_was();
}
