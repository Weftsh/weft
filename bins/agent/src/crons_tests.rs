//! Which crons are due at a check, and what is not called where a file the check reads cannot be read.

use weft_testkit::{TempDir, traced};

use super::*;
use crate::kept_file::tests::{there_and_unreadable, unreadable, warned_of};

fn at_minute(minute: u64) -> Timestamp {
    Timestamp::from_millis(minute * 60_000 + 7_000)
}

#[test]
fn a_restarted_agent_never_covers_a_minute_twice() {
    let data = TempDir::new("agent-crons");
    let first = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
    let window = first.window(at_minute(100)).expect("a first check covers the current minute");
    assert_eq!(window, (99, 100));
    assert_eq!(first.take(&RoutingTable::default(), window), Ok(Vec::new()));
    // A restart in the same minute (CronFiringMC.must-fail-forgetful is the version that forgets).
    let restarted = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
    assert_eq!(restarted.window(at_minute(100)), None);
    assert_eq!(restarted.window(at_minute(103)), Some((100, 103)));
}

#[test]
fn makes_the_servers_own_key_once_readable_by_its_user_alone() {
    use std::os::unix::fs::PermissionsExt;

    let data = TempDir::new("agent-crons");
    let crons = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
    let key = crons.local_key().unwrap();
    assert_eq!(key.len(), 64);
    assert!(key.bytes().all(|b| b.is_ascii_hexdigit()), "{key}");
    let mode = std::fs::metadata(data.path().join(LOCAL_KEY_FILE)).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let again = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
    assert_eq!(again.local_key().unwrap(), key, "kept, so the router and a restarted agent agree");
    assert_ne!(Crons::new(TempDir::new("agent-crons").path().to_path_buf(), "x").local_key().unwrap(), key);
}

#[test]
fn calls_nothing_when_the_watermark_cannot_be_written() {
    let data = TempDir::new("agent-crons");
    let crons = Crons::new(data.path().join("missing"), "http://127.0.0.1:1");
    let refused = crons.take(&RoutingTable::default(), (99, 100)).unwrap_err();
    assert!(refused.contains("no cron runs"), "{refused}");
}

/// Builds of prj_1 and prj_2 on this server, each with a cron every minute.
fn builds_with_a_cron(data: &TempDir) {
    for project in ["prj_1", "prj_2"] {
        let builds = data.path().join("builds").join(project);
        std::fs::create_dir_all(&builds).unwrap();
        let mut spec = DeploySpec::empty(weft_domain::ConfigKind::Vercel);
        let task = weft_domain::CronTask::Path("/api/tidy".to_owned());
        spec.crons.push(weft_domain::Cron { task, schedule: "* * * * *".to_owned() });
        std::fs::write(builds.join("rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
    }
}

#[test]
fn a_clock_set_right_after_a_day_ahead_holds_no_cron_back_and_the_projects_logs_say_so() {
    let data = TempDir::new("agent-crons-clock");
    builds_with_a_cron(&data);
    let table: RoutingTable = serde_json::from_value(serde_json::json!({"routes": [
        {"host": "blog.weft.test", "project": "prj_2", "revision": "rev_1", "environment": "production"}
    ]}))
    .unwrap();
    let crons = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
    let ahead = crons.window(at_minute(100 + 24 * 60)).unwrap();
    assert_eq!(crons.take(&table, ahead).unwrap().len(), 1);
    let right = crons.window(at_minute(100));
    assert_eq!(right, Some((99, 100)), "the minute it is now, not a day from now");
    let said = crons.set_right(&table, at_minute(100));
    let [(project, _, text)] = said.as_slice() else { panic!("{said:?}") };
    assert_eq!(project, "prj_2");
    assert!(text.starts_with("this server's clock was 1440 minutes ahead"), "{text}");
    assert_eq!(crons.take(&table, right.unwrap()).unwrap().len(), 1);
    assert!(crons.set_right(&table, at_minute(101)).is_empty(), "said once");
    assert_eq!(crons.window(at_minute(101)), Some((100, 101)));
}

#[test]
fn runs_the_crons_of_each_production_this_server_is_home_to_and_none_of_a_spread() {
    let data = TempDir::new("agent-crons-spread");
    builds_with_a_cron(&data);
    let table: RoutingTable = serde_json::from_value(serde_json::json!({"routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production",
         "spread_from": "srv_home"},
        {"host": "blog.weft.test", "project": "prj_2", "revision": "rev_1", "environment": "production"}
    ]}))
    .unwrap();
    let due = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1").take(&table, (99, 100)).unwrap();
    let hosts: Vec<&str> = due.iter().map(|due| due.host.as_str()).collect();
    assert_eq!(hosts, ["blog.weft.test"], "shop's crons run at its home alone");
}

#[test]
fn runs_the_crons_of_an_app_that_is_moving_on_one_of_its_two_servers_at_a_time() {
    let data = TempDir::new("agent-crons-moving");
    let builds = data.path().join("builds").join("prj_1");
    std::fs::create_dir_all(&builds).unwrap();
    let mut spec = DeploySpec::empty(weft_domain::ConfigKind::Vercel);
    let task = weft_domain::CronTask::Command("npm run bill".to_owned());
    spec.crons.push(weft_domain::Cron { task, schedule: "* * * * *".to_owned() });
    std::fs::write(builds.join("rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
    let due = |moving: serde_json::Value| {
        let table: RoutingTable = serde_json::from_value(serde_json::json!({"routes": [
            {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1",
             "environment": "production", "moving": moving}
        ]}))
        .unwrap();
        Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1").take(&table, (99, 100)).unwrap().len()
    };
    let part = |part: &str| due(serde_json::json!({"part": part, "id": "mov_1", "to": "203.0.113.9"}));
    // The server it leaves, and the one it moves to: before the switch, then after it.
    assert_eq!((part("leaving"), part("arriving")), (1, 0));
    assert_eq!((part("forwarding"), part("arrived")), (0, 1));
    assert_eq!(due(serde_json::Value::Null), 1, "an app that is not moving");
}

/// `CronUnreadMC`.
#[test]
fn a_watermark_that_cannot_be_read_runs_no_cron_at_that_check_and_the_next_minute_runs_as_usual() {
    let data = TempDir::new("agent-crons-unread");
    let crons = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
    let window = crons.window(at_minute(100)).unwrap();
    crons.take(&RoutingTable::default(), window).unwrap();
    unreadable(&data.path().join(WATERMARK));

    let (window, events) = traced(|| crons.window(at_minute(100)));

    // CronUnreadMC.must-fail is the version that takes it for none, and calls the minute again.
    assert_eq!(window, None, "minute 100 may have been called already");
    let [event] = events.as_slice() else { panic!("one line: {events:?}") };
    assert_eq!(event.level.as_str(), "ERROR");
    assert!(event.fields.get("error").is_some_and(|why| why.contains("symbolic links")), "{event:?}");
    let restarted = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
    assert_eq!(restarted.window(at_minute(100)), None, "written anew");
    assert_eq!(restarted.window(at_minute(101)), Some((100, 101)));
}

/// The build may have crons, and which they are cannot be known: none of its minutes is made up for later.
#[test]
fn a_build_whose_settings_cannot_be_read_has_its_crons_passed_over_and_the_log_says_so_once_a_check() {
    for cannot_be_read in [unreadable, there_and_unreadable] {
        let data = TempDir::new("agent-crons-unread-build");
        builds_with_a_cron(&data);
        let kept = data.path().join("builds/prj_1/rev_1.deploy.json");
        let mut spec: DeploySpec = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
        // At minute 100 of the day alone.
        let task = CronTask::Path("/api/bill".to_owned());
        spec.crons.push(weft_domain::Cron { task, schedule: "40 1 * * *".to_owned() });
        let readable = serde_json::to_vec(&spec).unwrap();
        std::fs::write(&kept, &readable).unwrap();
        let table: RoutingTable = serde_json::from_value(serde_json::json!({"routes": [
            {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"},
            {"host": "shop.test", "project": "prj_1", "revision": "rev_1", "environment": "production"},
            {"host": "blog.weft.test", "project": "prj_2", "revision": "rev_1", "environment": "production"}
        ]}))
        .unwrap();
        let crons = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
        let due = |minute: u64| {
            let window = crons.window(at_minute(minute)).unwrap();
            let due = crons.take(&table, window).unwrap().into_iter();
            due.map(|due| (due.project, due.task)).collect::<Vec<_>>()
        };
        let tidy = |project: &str| (project.to_owned(), CronTask::Path("/api/tidy".to_owned()));
        // The clock was ahead until now, which has the check look at the builds twice.
        due(200);
        cannot_be_read(&kept);

        let ((_, ran), events) = traced(|| (crons.set_right(&table, at_minute(100)), due(100)));

        assert_eq!(ran, [tidy("prj_2")], "the crons of every other app run");
        assert_eq!(warned_of(&events, &kept), 1, "{events:?}");
        let said = events.iter().find(|event| event.fields.contains_key("path")).unwrap();
        let field = |name: &str| said.fields.get(name).map(String::as_str);
        assert_eq!((field("project"), field("revision")), (Some("prj_1"), Some("rev_1")));
        std::fs::remove_file(&kept).unwrap();
        std::fs::write(&kept, &readable).unwrap();
        let (ran, events) = traced(|| due(101));
        assert_eq!(ran, [tidy("prj_1"), tidy("prj_2")], "and not the bill of the minute passed over");
        assert_eq!(warned_of(&events, &kept), 0);
    }
}
