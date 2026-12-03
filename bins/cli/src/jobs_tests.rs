use weft_contracts::LastDeliveryView;

use super::*;

const NOW: u64 = 1_800_000_000_000;

fn job(state: &str) -> JobView {
    JobView {
        id: "bgj_one".to_owned(),
        path: "/api/email".to_owned(),
        state: state.to_owned(),
        size: 14,
        attempts: 0,
        max_attempts: 5,
        created_at: NOW - 60_000,
        due: None,
        settled_at: None,
        last: None,
    }
}

#[test]
fn says_when_a_queued_job_is_delivered_and_how_often_at_most() {
    // Queued with no delay a moment after this machine's clock read NOW: due as soon as it can be.
    let now = JobView { created_at: NOW + 40, due: Some(NOW + 40), ..job("waiting") };
    let said = text(&JobsDone::Queued("shop".to_owned(), now), NOW);
    assert_eq!(
        said,
        "Queued bgj_one: shop's production gets POST /api/email as soon as its server takes it, and again until it \
         answers 2xx, 5 times at most."
    );
    let later = JobView { created_at: NOW + 40, due: Some(NOW + 120_040), max_attempts: 1, ..job("waiting") };
    let said = text(&JobsDone::Queued("shop".to_owned(), later), NOW);
    assert!(said.contains("POST /api/email in 2 minutes"), "{said}");
    assert!(said.ends_with("once at most."), "{said}");
}

#[test]
fn lists_each_job_with_its_state_deliveries_size_and_last_answer() {
    let done = JobView {
        attempts: 1,
        settled_at: Some(NOW - 180_000),
        last: Some(LastDeliveryView { at: NOW - 180_000, attempt: 1, status: Some(200), why: None }),
        ..job("done")
    };
    let retrying = JobView {
        id: "bgj_two".to_owned(),
        attempts: 2,
        size: 2_000,
        due: Some(NOW + 60_000),
        last: Some(LastDeliveryView {
            at: NOW - 30_000,
            attempt: 2,
            status: None,
            why: Some("timed out after 300 s".to_owned()),
        }),
        ..job("waiting")
    };
    let listed =
        text(&JobsDone::Listed(JobList { project: "shop".to_owned(), jobs: vec![retrying, done] }), NOW);
    let lines: Vec<&str> = listed.lines().collect();
    assert_eq!(lines.len(), 3, "{listed}");
    assert!(lines[0].starts_with("ID  "), "{listed}");
    assert!(lines[1].contains("waiting, due in 1 minute"), "{listed}");
    assert!(lines[1].contains("2 of 5") && lines[1].contains("2 KiB"), "{listed}");
    assert!(lines[1].ends_with("no answer: timed out after 300 s, less than a minute ago"), "{listed}");
    assert!(lines[2].contains("done") && lines[2].contains("14 bytes"), "{listed}");
    assert!(lines[2].ends_with("answered 200, 3 minutes ago"), "{listed}");
}

#[test]
fn says_how_to_queue_one_when_a_project_has_none() {
    let said = text(&JobsDone::Listed(JobList { project: "shop".to_owned(), jobs: Vec::new() }), NOW);
    assert!(said.starts_with("shop has no background jobs yet."), "{said}");
    assert!(said.contains("weft jobs enqueue shop --path"), "{said}");
}
