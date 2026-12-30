//! When the agent reads its routing table, and when it claims again with the one it has (`specs/tla/HeldClaim.tla`,
//! `ClaimAgain`), against a control plane that answers each claim as the test says.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use weft_adapter_fakes::{MemoryRuntime, ScriptedRunner};
use weft_testkit::{TempDir, traced};

use crate::claimed::beside_a_job::{build, routing, running};
use crate::claimed::tests::{agent_of, answering_tagged};
use crate::held::EVERY;
use crate::kept_file::tests::{unreadable, warned_of};

/// What a control plane says to one claim, and what happens before it does.
struct Answer {
    held: bool,
    status: u16,
    says: Value,
    meanwhile: Box<dyn Fn(&mut Value) + Send + Sync>,
}

/// Said at once.
fn at_once(says: Value) -> Answer {
    Answer { held: false, status: 200, says, meanwhile: Box::new(|_| {}) }
}

/// Said to a claim held a little longer than an answer at once takes.
fn held(says: Value) -> Answer {
    Answer { held: true, ..at_once(says) }
}

impl Answer {
    /// With `change` made to the routing table while the claim is there.
    fn meanwhile(self, change: impl Fn(&mut Value) + Send + Sync + 'static) -> Self {
        Self { meanwhile: Box::new(change), ..self }
    }
}

/// Runs the agent's loop of claims on `table`, one claim for each of `answers` and a last one that stops it, and hands
/// back the calls it made for its table, its work and its lines, in order: `read`, `claim <missing revisions>` (with
/// `, older` where it has another table than this one, and `, untagged` where it did not say which or was not to be
/// held), `ask for a release` (a claim that says the table cannot be read), `report <members the router lets in>`,
/// `said <line>`.
fn calls(tagged: bool, table: Value, answers: Vec<Answer>, runtime: &Arc<MemoryRuntime>) -> Vec<String> {
    let data = TempDir::new("agent-table");
    build(&data, "rev_1");
    let (stop, calls) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())));
    let (stops, called, here) = (Arc::clone(&stop), Arc::clone(&calls), data.path().join("routes.json"));
    let (table, answers) = (Mutex::new(table), Mutex::new(answers.into_iter()));
    let tag = |table: &str| {
        format!("\"{:x}\"", table.bytes().fold(7_u64, |sum, b| sum.wrapping_mul(31) + u64::from(b)))
    };
    let answer = move |first: &str, sent: &str| {
        let sent: Value = serde_json::from_str(sent).unwrap_or_default();
        let call = |said: String| called.lock().unwrap().push(said);
        if first.contains("/agent/routes?") {
            call("read".to_owned());
            let table = table.lock().unwrap();
            return (if table["down"] == true { 503 } else { 200 }, table.to_string());
        }
        if first.contains("/report ") {
            let router: Value = serde_json::from_slice(&std::fs::read(&here).unwrap()).unwrap();
            call(format!("report {}", router["sign_in"]["members"]));
            table.lock().unwrap()["down"] = json!(false);
        }
        for line in sent["lines"].as_array().into_iter().flatten() {
            call(format!("said {}", line["text"].as_str().unwrap()));
        }
        if !first.contains("/agent/claim ") {
            return (200, "{}".to_owned());
        }
        let missing: Vec<&str> =
            sent["missing"].as_array().into_iter().flatten().filter_map(|m| m["revision"].as_str()).collect();
        let has = match (sent["wait_seconds"].as_u64(), sent["routes"].as_str()) {
            (Some(20), Some(has)) if has == tag(&table.lock().unwrap().to_string()) => "",
            (Some(20), Some(_)) => ", older",
            _ => ", untagged",
        };
        call(match sent["routes_unread"].as_str() {
            Some(_) => "ask for a release".to_owned(),
            None => format!("claim {}{has}", missing.join(" ")),
        });
        let Some(answer) = answers.lock().unwrap().next() else {
            stops.store(true, Ordering::SeqCst);
            return (200, "{}".to_owned());
        };
        (answer.meanwhile)(&mut table.lock().unwrap());
        if answer.held {
            std::thread::sleep(EVERY + Duration::from_millis(100));
        }
        (answer.status, answer.says.to_string())
    };
    let url = answering_tagged(answer, move |body| tagged.then(|| tag(body)));
    let agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(runtime));
    agent.run_jobs_until(&stop);
    let calls = calls.lock().unwrap();
    calls.clone()
}

/// The idle agent read its table with every claim, and the control plane made it twice a turn. With none read, all else
/// a turn does is done: what crashed is started again and its last words sent, and what has no build here is asked for.
#[test]
fn a_hold_that_ran_out_is_followed_by_a_claim_with_the_same_table_and_no_read() {
    let mut table = routing("rev_1", None);
    let preview = json!({"host": "shop-git-x.weft.test", "project": "prj_1", "revision": "rev_9",
        "environment": "preview"});
    table["routes"].as_array_mut().unwrap().push(preview);
    let runtime = Arc::new(MemoryRuntime::default());
    let crashes = Arc::clone(&runtime);
    let crash = move |_: &mut Value| crashes.exit("prj_1.rev_1.worker", Some(1), "boom\n");
    let answers = vec![held(json!({})).meanwhile(crash), held(json!({}))];
    let calls = calls(true, table, answers, &runtime);
    let but_lines: Vec<&String> = calls.iter().filter(|call| !call.starts_with("said ")).collect();
    assert_eq!(but_lines, ["read", "claim rev_9", "claim rev_9", "claim rev_9"], "{calls:?}");
    let place = |call: &str| calls.iter().position(|one| one == call);
    assert_eq!(place("said boom"), Some(2), "sent before the next claim: {calls:?}");
    assert_eq!(running(&*runtime), ["rev_1"]);
}

/// `HeldClaimMC.must-fail-trusts-any.cfg`: an agent that trusts its table after any answer never hears of a change.
#[test]
fn the_table_is_read_after_every_other_answer() {
    let update = json!({"update": weft_contracts::Update::GoBack});
    let others = [
        ("the table moved", at_once(json!({"changed": true}))),
        ("the table moved while the claim was held", held(json!({"changed": true}))),
        ("a control plane that holds no claims", at_once(json!({}))),
        ("a release to go back to", held(update)),
        ("an error", Answer { status: 503, ..held(json!({"code": "unavailable", "message": "closing"})) }),
    ];
    std::thread::scope(|scope| {
        for (what, answer) in others {
            scope.spawn(move || {
                let calls = calls(true, routing("rev_1", None), vec![answer], &Arc::default());
                assert_eq!(calls, ["read", "claim ", "read", "claim "], "{what}");
            });
        }
        // Claims that did not say which table this server has, or were not to be held: slow to answer is not held.
        let leaving = routing("rev_1", Some(json!({"part": "leaving", "id": "mov_1"})));
        for (what, tagged, table) in
            [("no ETag", false, routing("rev_1", None)), ("a move waits on this server", true, leaving)]
        {
            scope.spawn(move || {
                let calls = calls(tagged, table, vec![held(json!({}))], &Arc::default());
                assert_eq!(calls, ["read", "claim , untagged", "read", "claim , untagged"], "{what}");
            });
        }
    });
}

/// The table of a control plane newer than the agent, which it cannot read, is never the one the agent has: the tag is a
/// digest of the bytes sent. So the next claim hears that it moved, and the agent asks for the release that reads it.
#[test]
fn a_table_it_cannot_read_is_found_by_the_next_claim_after_a_hold_that_ran_out() {
    let newer = |table: &mut Value| table["routes"] = json!("as a later release says them");
    let answers = vec![held(json!({})), held(json!({})).meanwhile(newer), at_once(json!({"changed": true}))];
    let calls = calls(true, routing("rev_1", None), answers, &Arc::default());
    assert_eq!(calls, ["read", "claim ", "claim ", "claim , older", "read", "ask for a release"]);
}

/// `next_for` hands out a job before it compares the table, so the answer that holds one says nothing of the table.
#[test]
fn a_member_removed_before_a_claim_that_gives_a_job_is_kept_out_before_the_job_is_done() {
    let members = |names: Value| json!({"url": "http://weft.test", "key": "ed25519:00", "members": names});
    let mut table = routing("rev_1", None);
    table["sign_in"] = members(json!(["stays", "goes"]));
    // Its build is not here, so it is over at once.
    let work = json!({"kind": "run", "project": "prj_1", "revision": "rev_7", "command": "ls"});
    let job = json!({"job": {"id": "job_7", "work": work, "lease_seconds": 30}});
    let removed = move |table: &mut Value| table["sign_in"] = members(json!(["stays"]));
    let answers = |down: bool| {
        let goes_down = move |table: &mut Value| table["down"] = json!(down);
        vec![held(json!({})).meanwhile(removed), at_once(job.clone()).meanwhile(goes_down)]
    };
    let ran = calls(true, table.clone(), answers(false), &Arc::default());
    let first = ["read", "claim ", "claim , older", "read", "report [\"stays\"]"];
    assert_eq!(ran[..5], first, "{ran:?}");

    // A read that fails does not stop the job.
    let ran = calls(true, table, answers(true), &Arc::default());
    let first = ["read", "claim ", "claim , older", "read", "report [\"stays\",\"goes\"]"];
    assert_eq!(ran[..5], first, "{ran:?}");
}

#[test]
fn a_table_on_disk_that_cannot_be_read_is_none_and_the_log_says_why() {
    let data = TempDir::new("agent-table-unread");
    let path = data.path().join("routes.json");
    let read = || traced(|| crate::last_routes(data.path()));
    let (table, events) = read();
    assert!(table.is_none() && events.is_empty(), "there is none yet: {events:?}");
    unreadable(&path);
    let (table, events) = read();
    assert!(table.is_none());
    assert_eq!((warned_of(&events, &path), events.len()), (1, 1), "{events:?}");
}
