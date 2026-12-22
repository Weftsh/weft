//! What `{:?}` says of an answer that holds a secret under a name that does not say so (decision 0119).

use super::*;

#[test]
fn an_address_that_lets_in_whoever_holds_it_is_never_shown_in_debug_output() {
    let url = || "https://shop.example/.weft/logs?grant=let-me-in".to_owned();
    let link = RouterLink { server: "srv_a".to_owned(), url: url(), expires_at: 1 };
    let shared = ShareLinkView { url: url(), expires_at: 1, id: "shr_a".to_owned() };
    let upload = UploadView {
        id: "upl_a".to_owned(),
        project: "shop".to_owned(),
        place: "bucket".to_owned(),
        method: "PUT".to_owned(),
        url: url(),
        bytes: 5,
        expires_at: 1,
    };
    let shown = format!("{:?} {shared:?} {upload:?}", RouterLinks { links: vec![link] });
    assert!(!shown.contains("let-me-in"), "{shown}");
    assert!(["srv_a", "shr_a", "upl_a"].iter().all(|id| shown.contains(id)), "{shown}");
}

#[test]
fn a_server_s_install_script_is_never_shown_in_debug_output() {
    let script = InstallScript { id: "srv_a".to_owned(), script: "WEFT_AGENT_TOKEN=let-me-in".to_owned() };
    let shown = format!("{script:?}");
    assert!(!shown.contains("let-me-in") && shown.contains("srv_a"), "{shown}");
}

#[test]
fn a_build_s_work_shows_the_names_of_its_variables_alone() {
    let work = serde_json::json!({
        "kind": "build", "project": "prj_shop", "revision": "rev_1", "repo": "acme/shop", "branch": "main",
        "env": { "DATABASE_URL": "postgres://let-me-in" },
    });
    let work: Work = serde_json::from_value(work).unwrap();
    let shown = format!("{:?}", AssignedJob { id: "job_1".to_owned(), work, lease_seconds: 60 });
    assert!(!shown.contains("let-me-in"), "{shown}");
    assert!(["job_1", "rev_1", "DATABASE_URL"].iter().all(|word| shown.contains(word)), "{shown}");
}

#[test]
fn a_job_s_delivery_shows_neither_its_app_s_key_nor_what_it_carries() {
    let delivery = AssignedDelivery {
        job: "job_1".to_owned(),
        project: "prj_shop".to_owned(),
        host: "shop.example".to_owned(),
        path: "/api/mail".to_owned(),
        payload: "to let-me-in@example.com".to_owned(),
        attempt: 1,
        key: "let-me-in".to_owned(),
        lease_seconds: 60,
    };
    let shown = format!("{:?}", Deliveries { deliveries: vec![delivery] });
    assert!(!shown.contains("let-me-in") && shown.contains("job_1"), "{shown}");
}
