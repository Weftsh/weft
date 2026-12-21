//! enrich_tls: an `active` word wins over a stale wait/refusal; live domains keep their detail.

use weft_contracts::DomainView;
use weft_domain::{HostTls, ServerApps, ServerId, Timestamp};

use super::{apply_problems, problems_for};

fn word(server: &str, tls: Vec<HostTls>) -> ServerApps {
    ServerApps {
        server: ServerId::parse(server).unwrap(),
        at: Timestamp::from_millis(1),
        apps: Vec::new(),
        tls,
    }
}

fn wait(host: &str, detail: &str) -> HostTls {
    HostTls {
        host: host.into(),
        state: "waiting_dns".into(),
        detail: Some(detail.into()),
        not_after: None,
        failures: None,
        retry_at: Some(20_000),
        observed: vec!["198.51.100.10".into()],
        expected: vec!["203.0.113.50".into()],
    }
}

fn active(host: &str) -> HostTls {
    HostTls {
        host: host.into(),
        state: "active".into(),
        detail: None,
        not_after: Some(9_999_999_999),
        failures: None,
        retry_at: None,
        observed: Vec::new(),
        expected: Vec::new(),
    }
}

#[test]
fn problems_for_ignores_waiting_dns_when_another_word_reports_active() {
    let words = vec![
        word("srv_1", vec![wait("api.example.com", "api.example.com: waiting for DNS")]),
        word("srv_2", vec![active("api.example.com")]),
    ];
    assert!(problems_for(&words).is_empty(), "active on one server drops the other's wait");
}

#[test]
fn problems_for_keeps_a_wait_when_no_server_reports_active() {
    let words = vec![word("srv_1", vec![wait("api.example.com", "still pointing elsewhere")])];
    let problems = problems_for(&words);
    assert_eq!(problems.get("api.example.com").map(String::as_str), Some("still pointing elsewhere"));
}

#[test]
fn apply_problems_skips_domains_already_live() {
    let problems = std::collections::BTreeMap::from([(
        "api.example.com".to_owned(),
        "stale wait that must not overwrite live".to_owned(),
    )]);
    let mut domains = vec![DomainView {
        domain: "api.example.com".into(),
        url: "https://api.example.com".into(),
        records: Vec::new(),
        status: Some("live".into()),
        status_detail: Some("serving".into()),
    }];
    apply_problems(&mut domains, &problems);
    assert_eq!(domains[0].status_detail.as_deref(), Some("serving"));
}
