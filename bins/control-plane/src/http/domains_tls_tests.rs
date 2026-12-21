//! enrich_tls: an `active` word wins over a stale wait/refusal; live domains keep their detail.

use weft_contracts::DomainView;
use weft_domain::{SaidTls, ServerApps, ServerId, ServerTls, Timestamp};

use super::{apply_problems, problems_for};

const NOW: Timestamp = Timestamp::from_millis(9_000_000_000);

fn word(server: &str, tls: Vec<SaidTls>) -> ServerApps {
    ServerApps {
        server: ServerId::parse(server).unwrap(),
        at: Timestamp::from_millis(1),
        apps: Vec::new(),
        tls: ServerTls::held(tls),
    }
}

fn wait(host: &str, detail: &str) -> SaidTls {
    SaidTls {
        host: host.into(),
        state: "waiting_dns".into(),
        detail: Some(detail.into()),
        retry_at: Some(20_000),
        observed: vec!["198.51.100.10".into()],
        expected: vec!["203.0.113.50".into()],
        ..SaidTls::default()
    }
}

fn active(host: &str) -> SaidTls {
    SaidTls {
        host: host.into(),
        state: "active".into(),
        not_after: Some(9_999_999_999),
        ..SaidTls::default()
    }
}

#[test]
fn problems_for_ignores_waiting_dns_when_another_word_reports_active() {
    let words = vec![
        word("srv_1", vec![wait("api.example.com", "api.example.com: waiting for DNS")]),
        word("srv_2", vec![active("api.example.com")]),
    ];
    assert!(problems_for(&words, NOW).is_empty(), "active on one server drops the other's wait");
}

#[test]
fn problems_for_keeps_a_wait_when_no_server_reports_active() {
    let words = vec![word("srv_1", vec![wait("api.example.com", "still pointing elsewhere")])];
    let problems = problems_for(&words, NOW);
    assert_eq!(problems.get("api.example.com").map(String::as_str), Some("still pointing elsewhere"));
}

#[test]
fn a_certificate_that_ran_out_says_nothing_is_well() {
    let ran_out = SaidTls { not_after: Some(NOW.as_millis()), ..active("api.example.com") };
    let words = vec![
        word("srv_1", vec![ran_out.clone()]),
        word("srv_2", vec![wait("api.example.com", "still pointing elsewhere")]),
    ];
    let why = |words: &[ServerApps]| problems_for(words, NOW).remove("api.example.com");
    assert_eq!(
        why(&words).as_deref(),
        Some("api.example.com: its certificate ran out on 1970-04-15T04:00:00.000Z")
    );
    let refused = SaidTls { failures: Some(2), detail: Some("rateLimited".into()), ..ran_out };
    assert_eq!(why(&[word("srv_1", vec![refused])]).as_deref(), Some("rateLimited"));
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
