use super::*;
use weft_adapter_crypto::RandomTokens;

fn owner(team: &str, caller: &str) -> TaskOwner {
    TaskOwner { team: team.into(), caller: caller.into() }
}

#[test]
fn create_complete_and_get() {
    let store = TaskStore::default();
    let tokens = RandomTokens;
    let a = owner("team_a", "member:alice");
    let created = store.create(&a, "Building shop", &tokens).unwrap();
    let id = created["taskId"].as_str().unwrap().to_owned();
    assert!(id.starts_with("task_"));
    assert_ne!(id, "task_1");
    assert_eq!(created["status"], "working");
    assert!(created["createdAt"].as_str().unwrap().contains('T'));
    assert!(created["createdAt"].as_str().unwrap().ends_with('Z'));
    store.complete(&id, json!({ "content": [{ "type": "text", "text": "ok" }], "isError": false }));
    let got = store.get(&a, &id).unwrap();
    assert_eq!(got["status"], "completed");
    assert!(matches!(store.result_only(&a, &id), Some(Ok(_))));
}

#[test]
fn other_owner_cannot_get_result_or_cancel() {
    let store = TaskStore::default();
    let tokens = RandomTokens;
    let a = owner("team_a", "member:alice");
    let b = owner("team_b", "member:bob");
    let id = store.create(&a, "Deploy", &tokens).unwrap()["taskId"].as_str().unwrap().to_owned();
    assert!(store.get(&b, &id).is_none());
    assert!(store.result_only(&b, &id).is_none());
    assert!(store.cancel(&b, &id).is_none());
    assert_eq!(store.get(&a, &id).unwrap()["status"], "working");
}

#[test]
fn cancel_blocks_late_complete() {
    let store = TaskStore::default();
    let tokens = RandomTokens;
    let a = owner("team_a", "member:alice");
    let id = store.create(&a, "Provisioning", &tokens).unwrap()["taskId"].as_str().unwrap().to_owned();
    assert_eq!(store.cancel(&a, &id), Some(true));
    assert_eq!(store.get(&a, &id).unwrap()["status"], "cancelled");
    assert!(!store.complete(&id, json!({ "ok": true })));
    assert_eq!(store.get(&a, &id).unwrap()["status"], "cancelled");
}

#[test]
fn rfc3339_formats_known_epoch() {
    assert_eq!(rfc3339_from_secs(0), "1970-01-01T00:00:00Z");
    assert_eq!(rfc3339_from_secs(1_725_000_000), "2024-08-30T06:40:00Z");
}

#[test]
fn task_ids_are_unguesable() {
    let store = TaskStore::default();
    let tokens = RandomTokens;
    let a = owner("team_a", "member:alice");
    let first = store.create(&a, "one", &tokens).unwrap()["taskId"].as_str().unwrap().to_owned();
    let second = store.create(&a, "two", &tokens).unwrap()["taskId"].as_str().unwrap().to_owned();
    assert_ne!(first, second);
    assert!(!first.ends_with("_1"));
    assert!(!second.ends_with("_2"));
}

#[test]
fn flood_from_one_team_cannot_evict_another_teams_working() {
    let store = TaskStore::default();
    let tokens = RandomTokens;
    let victim = owner("team_b", "member:bob");
    let attacker = owner("team_a", "member:alice");
    let victim_id =
        store.create(&victim, "long deploy", &tokens).unwrap()["taskId"].as_str().unwrap().to_owned();
    // Flood attacker with many terminal tasks (complete immediately) well past the old global 256 cap.
    for i in 0..300 {
        let created = store.create(&attacker, &format!("noise {i}"), &tokens);
        let Ok(created) = created else {
            // Cap refuses more once attacker is full of working; finish working so terminals can rotate.
            break;
        };
        let id = created["taskId"].as_str().unwrap().to_owned();
        store.complete(&id, json!({ "ok": true }));
    }
    // Keep filling with create+complete cycles to exercise per-team terminal eviction.
    for i in 0..200 {
        let Ok(created) = store.create(&attacker, &format!("more {i}"), &tokens) else {
            break;
        };
        let id = created["taskId"].as_str().unwrap().to_owned();
        store.complete(&id, json!({ "ok": true }));
    }
    let got = store.get(&victim, &victim_id).expect("victim working task must survive attacker flood");
    assert_eq!(got["status"], "working", "{got}");
}

#[test]
fn refuses_create_when_team_working_cap_is_full() {
    let store = TaskStore::default();
    let tokens = RandomTokens;
    let a = owner("team_a", "member:alice");
    let mut working = Vec::new();
    for i in 0..MAX_PER_TEAM {
        let created = store.create(&a, &format!("w{i}"), &tokens).expect("under cap");
        working.push(created["taskId"].as_str().unwrap().to_owned());
    }
    let refused = store.create(&a, "one more", &tokens);
    assert!(refused.is_err(), "must refuse when all slots are Working");
    assert!(refused.unwrap_err().contains("capacity"));
    assert_eq!(store.get(&a, &working[0]).unwrap()["status"], "working");
}
