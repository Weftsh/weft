//! What several servers say of one host comes to one answer.

use weft_domain::{HostTls, SaidTls, Timestamp};

use super::troubles_in;

const NOW: Timestamp = Timestamp::from_millis(9_000_000_000);
const HOST: &str = "api.example.com";

fn said(state: &str, detail: Option<&str>, not_after: Option<u64>) -> HostTls {
    let detail = detail.map(str::to_owned);
    HostTls::held(SaidTls { host: HOST.into(), state: state.into(), detail, not_after, ..SaidTls::default() })
        .unwrap()
}

fn why(said: &[HostTls]) -> Option<String> {
    troubles_in(said, NOW).remove(HOST)
}

#[test]
fn a_wait_is_ignored_while_another_server_serves_a_certificate_in_force() {
    let waiting = said("waiting_dns", Some("waiting for DNS"), None);
    let active = said("active", None, Some(9_999_999_999));
    assert_eq!(why(&[waiting, active]), None, "active on one server drops the other's wait");
}

#[test]
fn a_wait_is_said_while_no_server_serves_a_certificate() {
    let waiting = said("waiting_dns", Some("still pointing elsewhere"), None);
    assert_eq!(why(&[waiting]).as_deref(), Some("still pointing elsewhere"));
}

#[test]
fn a_certificate_that_ran_out_does_not_say_that_all_is_well() {
    let ran_out = said("active", None, Some(NOW.as_millis()));
    let waiting = said("waiting_dns", Some("still pointing elsewhere"), None);
    assert_eq!(
        why(&[ran_out.clone(), waiting]).as_deref(),
        Some("api.example.com: its certificate ran out on 1970-04-15T04:00:00.000Z")
    );
    let refused = said("active", Some("rateLimited"), Some(NOW.as_millis()));
    assert_eq!(why(&[refused, ran_out]).as_deref(), Some("rateLimited"));
}
