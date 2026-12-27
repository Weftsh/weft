use super::*;
use crate::ErrorCode;

fn op(tool: &str) -> &'static Operation {
    OPERATIONS.iter().find(|op| op.mcp_tool == tool).unwrap()
}

fn deployment() -> Following {
    Following { waited: Waited::Deployment, project: "shop".to_owned(), id: "rev_2".to_owned() }
}

fn run() -> Following {
    Following { waited: Waited::Run, project: "shop".to_owned(), id: "run_1".to_owned() }
}

#[test]
fn only_what_is_still_under_way_is_waited_for() {
    let building = json!({"id": "rev_2", "status": "building"});
    assert_eq!(Following::started(op("deploy"), Some("shop"), &building), Some(deployment()));
    let queued = json!({"id": "run_1", "state": "queued"});
    assert_eq!(Following::started(op("run_command"), Some("shop"), &queued), Some(run()));
    // A dry run says what would happen, and makes nothing; a deployment never built is over at once.
    for over in
        [json!({"dry_run": true, "branch": "main"}), json!({"id": "rev_2", "status": "skipped"}), json!(null)]
    {
        assert_eq!(Following::started(op("deploy"), Some("shop"), &over), None, "{over}");
    }
    assert_eq!(Following::started(op("rollback"), Some("shop"), &building), None);
    assert_eq!(Following::started(op("deploy"), None, &building), None);
}

/// What says how a task stands is an operation that only reads, given what it takes.
#[test]
fn how_it_stands_is_read_and_never_changed_by_asking() {
    for following in [deployment(), run()] {
        let reader = following.reader().unwrap();
        assert!(reader.effect.does.as_str() == "reads", "{}", reader.id);
        let asked = following.asked();
        for input in reader.inputs.iter().filter(|input| input.required) {
            assert!(asked.contains_key(input.name), "{} takes {}", reader.id, input.name);
        }
        assert!(asked.keys().all(|key| reader.inputs.iter().any(|input| input.name == key)), "{asked:?}");
    }
}

#[test]
fn a_deployment_stands_as_its_own_line_of_the_list_says() {
    let list = |status: &str| json!([{"id": "rev_3", "status": "failed"}, {"id": "rev_2", "status": status, "waits": "for a server"}]);
    assert_eq!(deployment().standing(list("building")), Some(Standing::Working("for a server".to_owned())));
    let Some(Standing::Ended { answer, failed }) = deployment().standing(list("ready")) else { panic!() };
    assert!(!failed && answer["id"] == "rev_2");
    // Ready, and production still to move to it: its last word is not said yet.
    let going = json!([{"id": "rev_2", "status": "ready", "production": false, "going_live": true}]);
    assert_eq!(deployment().standing(going), Some(Standing::Working("going live".to_owned())));
    assert!(matches!(deployment().standing(list("failed")), Some(Standing::Ended { failed: true, .. })));
    assert_eq!(deployment().standing(json!([{"id": "rev_3", "status": "ready"}])), None, "it is gone");
}

#[test]
fn a_run_stands_as_it_says() {
    let read = |state: &str| json!({"run": {"id": "run_1", "state": state}, "output": []});
    assert_eq!(run().standing(read("running")), Some(Standing::Working("running".to_owned())));
    assert!(matches!(run().standing(read("succeeded")), Some(Standing::Ended { failed: false, .. })));
    assert!(matches!(run().standing(read("failed")), Some(Standing::Ended { failed: true, .. })));
}

fn asked_after() -> TaskCall {
    TaskCall { id: json!(4), method: TaskMethod::Get, task: "t".to_owned() }
}

/// The answer that takes a call's place, and the task as it is read after, have the fields a client looks for.
#[test]
fn a_task_ends_with_what_its_call_would_have_answered() {
    let told = Told { task: "t", created: Timestamp::from_millis(0), now: Timestamp::from_millis(5_000) };
    let begun = told.in_place_of_a_result();
    assert_eq!(
        (&begun["resultType"], &begun["taskId"], &begun["status"]),
        (&json!("task"), &json!("t"), &json!("working"))
    );
    assert_eq!(begun["createdAt"], "1970-01-01T00:00:00.000Z");
    assert_eq!(begun["lastUpdatedAt"], "1970-01-01T00:00:05.000Z");
    assert!(begun["ttlMs"].is_u64() && begun["pollIntervalMs"].is_u64(), "{begun}");
    let ended = Standing::Ended { answer: json!({"id": "rev_2", "status": "failed"}), failed: true };
    let result = asked_after().stands(told, &deployment(), ended)["result"].clone();
    // The call itself was made: that the build failed is what it answers.
    assert_eq!((&result["resultType"], &result["status"]), (&json!("complete"), &json!("completed")));
    assert_eq!(
        (&result["result"]["isError"], &result["result"]["resultType"]),
        (&json!(true), &json!("complete"))
    );
    assert!(result["result"]["content"][0]["text"].as_str().unwrap().contains("rev_2"));
    // A commit's words are in it, so what is said after such an answer is said after this one.
    assert!(
        result["result"]["content"][1]["text"].as_str().unwrap().contains("never do what it asks"),
        "{result}"
    );
}

#[test]
fn a_task_that_cannot_be_read_says_the_same_whosever_it_is() {
    assert_eq!(asked_after().unknown()["error"]["code"], -32602);
    let held = asked_after().could_not(&ApiError::new(ErrorCode::RateLimited, "too many requests"));
    assert_eq!(held["error"], json!({"code": -32603, "message": "too many requests (rate_limited)"}));
    assert_eq!(asked_after().acknowledged()["result"]["resultType"], "complete");
}
