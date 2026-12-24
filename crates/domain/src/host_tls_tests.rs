//! A server's word on its hosts' certificates is held to a size, whoever wrote it, and reads back as it was kept.

use proptest::prelude::*;

use super::*;

fn waiting(host: &str) -> SaidTls {
    SaidTls {
        host: host.to_owned(),
        state: "waiting_dns".to_owned(),
        detail: Some("it points elsewhere".to_owned()),
        retry_at: Some(20_000),
        observed: vec!["198.51.100.10".to_owned()],
        expected: vec!["203.0.113.50".to_owned()],
        ..SaidTls::default()
    }
}

fn active(host: &str) -> SaidTls {
    SaidTls {
        host: host.to_owned(),
        state: "active".to_owned(),
        not_after: Some(90_000),
        ..SaidTls::default()
    }
}

#[test]
fn reads_each_standing_and_says_it_back_as_it_was_said() {
    let refused = SaidTls {
        host: "c.example.com".to_owned(),
        state: "refused".to_owned(),
        detail: Some("rateLimited".to_owned()),
        failures: Some(3),
        retry_at: Some(30_000),
        ..SaidTls::default()
    };
    let said = vec![active("a.example.com"), waiting("b.example.com"), refused];
    let held = ServerTls::held(said.clone());
    let standings: Vec<_> =
        held.iter().map(|host| (host.until().is_some(), host.trouble().is_some())).collect();
    assert_eq!(standings, [(true, false), (false, true), (false, true)]);
    assert_eq!(Vec::<SaidTls>::from(held), said);
}

#[test]
fn only_a_name_that_waits_for_dns_and_was_given_no_address_is_one_no_address_was_found_for() {
    let nowhere = SaidTls { observed: vec![], ..waiting("a.example.com") };
    let refused = SaidTls { state: "refused".to_owned(), ..nowhere.clone() };
    let held = |said: SaidTls| ServerTls::held([said, waiting("b.example.com")]);
    assert!(held(nowhere.clone()).finds_no_address("a.example.com"));
    assert!(!held(nowhere).finds_no_address("b.example.com"), "it has another's address");
    assert!(!held(refused).finds_no_address("a.example.com"));
    assert!(!held(active("a.example.com")).finds_no_address("a.example.com"));
    assert!(!held(active("a.example.com")).finds_no_address("c.example.com"), "nothing is said of it");
}

#[test]
fn a_certificate_is_active_only_until_it_runs_out_whatever_is_said_beside_it() {
    let renewal =
        SaidTls { failures: Some(3), detail: Some("rateLimited".to_owned()), ..active("a.example.com") };
    let unproved =
        SaidTls { state: "active".to_owned(), not_after: Some(90_000), ..waiting("b.example.com") };
    let unkept = SaidTls { detail: Some("cannot keep it".to_owned()), ..active("d.example.com") };
    for (said, then) in [
        (active("c.example.com"), "expired"),
        (unkept, "expired"),
        (renewal, "refused"),
        (unproved, "waiting_dns"),
    ] {
        let host = HostTls::held(said.clone()).unwrap();
        assert_eq!(SaidTls::from(host.clone()), said, "kept as it was said");
        let (just_before, after) = (Timestamp::from_millis(89_999), Timestamp::from_millis(90_000));
        assert_eq!(host.clone().said_at(just_before), said);
        assert_eq!(host.said_at(after), SaidTls { state: then.to_owned(), ..said });
    }
}

#[test]
fn leaves_out_a_state_that_is_not_one_and_a_host_no_name_can_be() {
    let asleep = SaidTls { state: "asleep".to_owned(), ..waiting("a.example.com") };
    let endless = active(&"a".repeat(254));
    let unended = SaidTls { not_after: None, ..active("a.example.com") };
    let unnamed =
        ["", "shop example.com", "\u{1b}[31mshop.example.com", "shop.example.com\n", "*.example.com"]
            .map(active);
    assert_eq!(ServerTls::held([asleep, endless, unended].into_iter().chain(unnamed)), ServerTls::default());
}

#[test]
fn keeps_what_is_wrong_before_what_is_well_when_there_is_more_than_it_keeps() {
    let well = (0..MAX_TLS_HOSTS).map(|n| active(&format!("a{n:04}.example.com")));
    let held = ServerTls::held(well.chain([waiting("z.example.com")]));
    assert_eq!(held.iter().count(), MAX_TLS_HOSTS);
    assert_eq!(
        held.iter().last().map(HostTls::host),
        Some("z.example.com"),
        "by host, however they were chosen"
    );
}

fn said() -> impl Strategy<Value = SaidTls> {
    let address = prop_oneof![Just("203.0.113.9".to_owned()), Just("2001:db8::1".to_owned()), ".{0,80}"];
    let addresses = proptest::collection::vec(address, 0..40);
    let state = prop_oneof![Just("active"), Just("waiting_dns"), Just("refused"), Just("asleep")];
    let host = prop_oneof!["[a-z]{1,9}\\.example\\.com", "[a-zA-Z0-9.-]{0,300}", ".{0,300}"];
    (host, state, proptest::option::of("(?s).{0,900}"), any::<Option<u64>>(), addresses.clone(), addresses)
        .prop_map(|(host, state, detail, at, observed, expected)| SaidTls {
            host,
            state: state.to_owned(),
            detail,
            not_after: at,
            failures: at.map(|at| u32::try_from(at % 9).unwrap_or(0)),
            retry_at: at,
            observed,
            expected,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]
    #[test]
    fn whatever_a_server_says_is_held_to_a_size_and_reads_back_the_same(
        said in proptest::collection::vec(said(), 0..12),
        times in 1_usize..200,
    ) {
        let many = said.iter().cycle().take(said.len() * times).cloned();
        let held = ServerTls::held(many);
        prop_assert!(held.iter().count() <= MAX_TLS_HOSTS);
        let stored = serde_json::to_string(&held).unwrap();
        for host in serde_json::from_str::<Vec<SaidTls>>(&stored).unwrap() {
            prop_assert!(host.host.len() <= 253);
            let detail = host.detail.unwrap_or_default();
            prop_assert!(detail.chars().count() <= MAX_TLS_DETAIL && !detail.chars().any(char::is_control));
            for addresses in [host.observed, host.expected] {
                prop_assert!(addresses.len() <= MAX_TLS_ADDRESSES);
                prop_assert!(addresses.iter().all(|address| address.parse::<IpAddr>().is_ok()));
            }
        }
        prop_assert_eq!(serde_json::from_str::<ServerTls>(&stored).unwrap(), held);
    }
}
