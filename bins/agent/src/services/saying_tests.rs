use serde_json::{Value, json};

use super::*;
use crate::Agent;
use crate::services::told::tests::{PASSWORD, Plane, SAYS, database, seconds, server};

fn service(id: &str) -> AgentService {
    serde_json::from_value(database(id)).unwrap()
}

/// The states it was told, by call, each as `<id> <word>`.
fn heard(plane: &Plane) -> Vec<Vec<String>> {
    let word = |said: &Value| {
        let why = said["state"]["why"].as_str().map(|why| format!(": {why}")).unwrap_or_default();
        format!("{} {}{why}", said["id"].as_str().unwrap(), said["state"]["is"].as_str().unwrap())
    };
    let words = |sent: &Value| sent["services"].as_array().unwrap().iter().map(word).collect();
    plane.sent(SAYS).iter().map(words).collect()
}

fn stopped(agent: &Agent, id: &str, why: &str) {
    agent.services.saying.say(&service(id), Stands::Stopped { why: why.to_owned() }, None);
}

#[test]
fn a_word_goes_when_it_changes_and_all_of_them_once_a_minute() {
    let (_data, plane, agent) = server("agent-saying-changes", Some("a"));
    agent.refresh_routes(false).unwrap();
    let start = Instant::now();
    agent.tend_services(|| start);
    assert!(heard(&plane).is_empty(), "there is nothing to say yet");
    stopped(&agent, "svc_1", "it ended");
    stopped(&agent, "svc_2", "it ended");
    agent.tend_services(|| start + seconds(1));
    let both = ["svc_1 stopped: it ended", "svc_2 stopped: it ended"];
    assert_eq!(heard(&plane), [both]);
    for after in 2..60 {
        stopped(&agent, "svc_1", "it ended");
        agent.tend_services(|| start + seconds(after));
    }
    assert_eq!(heard(&plane).len(), 1, "the same is no news");
    stopped(&agent, "svc_1", "again");
    agent.tend_services(|| start + seconds(60));
    assert_eq!(heard(&plane)[1..], [["svc_1 stopped: again"]], "only what changed");
    agent.tend_services(|| start + seconds(61));
    assert_eq!(heard(&plane)[2..], [["svc_1 stopped: again", "svc_2 stopped: it ended"]]);
    agent.tend_services(|| start + seconds(100));
    assert_eq!(heard(&plane).len(), 3);
}

#[test]
fn a_word_that_got_no_answer_goes_again_and_never_after_a_newer_one() {
    let (_data, plane, agent) = server("agent-saying-again", Some("a"));
    let start = Instant::now();
    *plane.takes.lock().unwrap() = 503;
    stopped(&agent, "svc_1", "first");
    let looked = |after: u64| agent.tend_services(|| start + Duration::from_millis(after));
    looked(0);
    looked(999);
    assert_eq!(heard(&plane).len(), 1, "within a second");
    looked(1_000);
    assert_eq!(heard(&plane), [["svc_1 stopped: first"], ["svc_1 stopped: first"]]);
    // News goes at once, in place of the word before it.
    stopped(&agent, "svc_1", "second");
    looked(1_600);
    *plane.takes.lock().unwrap() = 200;
    looked(60_000);
    assert_eq!(heard(&plane)[2..], [["svc_1 stopped: second"], ["svc_1 stopped: second"]]);
    looked(200_000);
    assert_eq!(heard(&plane).len(), 4, "it was heard");
}

#[test]
fn the_wait_to_say_it_again_begins_once_the_call_is_over() {
    let (_data, plane, agent) = server("agent-saying-slow", Some("a"));
    *plane.takes.lock().unwrap() = 503;
    stopped(&agent, "svc_1", "it ended");
    let start = Instant::now();
    // The call takes 50 seconds.
    agent.tend_services(|| start + if heard(&plane).is_empty() { seconds(0) } else { seconds(50) });
    agent.tend_services(|| start + Duration::from_millis(50_999));
    assert_eq!(heard(&plane).len(), 1, "within a second of its end");
    agent.tend_services(|| start + seconds(51));
    assert_eq!(heard(&plane).len(), 2);
}

#[test]
fn what_was_said_while_a_call_was_under_way_is_not_taken_as_heard() {
    let (saying, now) = (Saying::default(), Instant::now());
    let of = service("svc_1");
    saying.say(&of, Stands::Running { port: 20_001 }, None);
    let (sent, all) = saying.due(None, now);
    saying.say(&of, Stands::Stopped { why: "it ended".to_owned() }, None);
    saying.heard(&sent, all, now);
    let (next, _) = saying.due(None, now);
    assert_eq!(next[0].state, ServiceState::Stopped { why: "it ended".into() });
    saying.heard(&next, false, now);
    assert!(saying.due(None, now).0.is_empty());
}

#[test]
fn removed_is_said_until_it_is_heard_with_no_service_left_and_then_no_more() {
    let (_data, plane, agent) = server("agent-saying-removed", Some("a"));
    *plane.services.lock().unwrap() = (200, json!({ "deleted": ["svc_1"] }));
    *plane.takes.lock().unwrap() = 503;
    agent.refresh_routes(false).unwrap();
    let start = Instant::now();
    agent.services.saying.removed("svc_1");
    agent.tend_services(|| start);
    *plane.takes.lock().unwrap() = 200;
    agent.tend_services(|| start + seconds(10));
    assert_eq!(heard(&plane), [["svc_1 removed"], ["svc_1 removed"]]);
    agent.tend_services(|| start + seconds(1_000));
    assert_eq!(heard(&plane).len(), 2, "with no service nothing is said");

    // Nor with the words of another, once the control plane names it no more.
    *plane.services.lock().unwrap() = (200, json!({ "services": [database("svc_2")] }));
    *plane.to_run.lock().unwrap() = Some("b");
    agent.refresh_routes(false).unwrap();
    stopped(&agent, "svc_2", "it ended");
    agent.tend_services(|| start + seconds(1_001));
    agent.tend_services(|| start + seconds(2_000));
    assert_eq!(heard(&plane)[2..], [["svc_2 stopped: it ended"], ["svc_2 stopped: it ended"]]);
}

#[test]
fn no_text_it_sends_holds_a_password_and_a_long_one_keeps_its_end() {
    let (_data, plane, agent) = server("agent-saying-secrets", Some("a"));
    let mut of = database("svc_1");
    of["variables"]["TLS_KEY"] = json!("made-up-line-1\nmade-up-line-2");
    of["work"] = json!({
        "id": "wrk_1", "until": 9, "object": "1.dump", "task": { "kind": "back_up", "command": [] },
        "bucket": { "endpoint": "e", "region": "r", "bucket": "b", "prefix": "p", "access_key_id": "id",
            "secret_access_key": "made-up-bucket-key" },
    });
    let of: AgentService = serde_json::from_value(of).unwrap();
    let broken = PASSWORD.replacen('-', "\0-", 1);
    // Its last 4,096 bytes begin inside the password.
    let long = format!("{PASSWORD}{}the end", "é".repeat(2_040));
    let said = format!("no: {PASSWORD}, {broken}, made-up-line-2 and made-up-bucket-key");
    let why = || said.clone();
    let states = [
        Stands::Starting { step: StartStep::Starting, why: Some(why()) },
        Stands::Stopped { why: why() },
        Stands::Failed { why: why() },
        Stands::Stopped { why: long },
    ];
    let start = Instant::now();
    for (after, stands) in (0..).zip(states) {
        agent.services.saying.say(&of, stands, Some(("wrk_1", WorkEnd::Failed { why: why() })));
        agent.tend_services(|| start + seconds(after));
    }
    let sent = plane.sent(SAYS);
    let hidden = "no: [redacted], [redacted], [redacted] and [redacted]";
    for sent in &sent[..3] {
        assert_eq!(sent["services"][0]["state"]["why"], hidden);
        assert_eq!(sent["services"][0]["ended"]["end"]["why"], hidden);
    }
    let long = sent[3]["services"][0]["state"]["why"].as_str().unwrap();
    assert!(long.ends_with("ééthe end") && (4_090..=4_096).contains(&long.len()), "{} bytes", long.len());
    for sent in sent {
        for part in ["made-up", "password"] {
            assert!(!sent.to_string().contains(part), "{sent}");
        }
    }
}

#[test]
fn a_backup_or_restore_that_ended_goes_with_the_services_word() {
    let (_data, plane, agent) = server("agent-saying-ended", Some("a"));
    let ends = [WorkEnd::BackedUp { bytes: 7, sha256: "0f".to_owned() }, WorkEnd::Restored];
    for end in ends {
        agent.services.saying.say(&service("svc_1"), Stands::Running { port: 20_001 }, Some(("wrk_1", end)));
        agent.tend_services(Instant::now);
    }
    let ended: Vec<_> = plane.sent(SAYS).iter().map(|sent| sent["services"][0]["ended"].clone()).collect();
    assert_eq!(
        ended,
        [
            json!({ "id": "wrk_1", "end": { "how": "backed_up", "bytes": 7, "sha256": "0f" } }),
            json!({ "id": "wrk_1", "end": { "how": "restored" } }),
        ]
    );
}
