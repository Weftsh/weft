use weft_ports::SignatureCheck as _;

use super::*;

fn headers(signing: &CallSigning, path: &str) -> std::collections::BTreeMap<&'static str, String> {
    signing.headers("POST", path, b"{}", "Bearer wsa1.server").into_iter().collect()
}

#[test]
fn signs_each_call_with_the_key_kept_in_the_data_folder() {
    let dir = weft_testkit::TempDir::new("agent-call-signing");
    let signing = CallSigning::at(dir.path());
    let signed = headers(&signing, "/v1/agent/claim");
    let key = &signed[KEY_HEADER];
    let signature = CallSignature::read(&signed[SIGNATURE_HEADER]).unwrap();
    assert!(signature.fresh(local_ms()), "signed now");
    let body_sha256 = weft_adapter_crypto::sha256_hex(b"{}");
    let call = |path| Call {
        method: "POST",
        path,
        at_ms: signature.at_ms,
        body_sha256: &body_sha256,
        authorization: "Bearer wsa1.server",
    };
    let check = weft_adapter_crypto::Ed25519Check;
    assert!(check.verify(key, &call("/v1/agent/claim").message(), &signature.signature));
    assert!(!check.verify(key, &call("/v1/agent/logs").message(), &signature.signature), "another call");
    let again = headers(&CallSigning::at(dir.path()), "/v1/agent/claim");
    assert_eq!(&again[KEY_HEADER], key, "the same key after a restart");
    assert!(dir.path().join(FILE).exists());
}

#[test]
fn signs_nothing_where_it_cannot_keep_a_key() {
    let dir = weft_testkit::TempDir::new("agent-call-signing-none");
    let not_a_folder = dir.path().join("file");
    std::fs::write(&not_a_folder, "").unwrap();
    assert!(CallSigning::at(&not_a_folder).headers("GET", "/v1/agent/storage", b"", "Bearer k").is_empty());
}

#[test]
fn signs_at_the_control_planes_time_only_when_its_own_clock_is_a_minute_out() {
    let dir = weft_testkit::TempDir::new("agent-call-clock");
    let signing = CallSigning::at(dir.path());
    let ours = 1_800_000_000_000;
    signing.heard_at(ours - 30_000, ours);
    assert_eq!(signing.now_ms(ours), ours, "half a minute out: its own clock");
    signing.heard_at(ours + 10 * 60_000, ours);
    assert_eq!(signing.now_ms(ours + 1_000), ours + 10 * 60_000 + 1_500, "ten minutes behind: theirs");
    signing.heard_at(ours - 10 * 60_000, ours);
    assert_eq!(signing.now_ms(ours), ours - 10 * 60_000 + 500, "ten minutes ahead: theirs");
    signing.heard_at(ours, ours);
    assert_eq!(signing.now_ms(ours), ours, "and its own again once the two agree");
}

/// A minute sent twice as it goes on is one minute to the control plane, though each answer says the time a little
/// differently.
#[test]
fn moves_what_it_dates_by_whole_minutes_and_by_the_same_until_a_clock_is_changed() {
    let dir = weft_testkit::TempDir::new("agent-dated-minutes");
    let signing = CallSigning::at(dir.path());
    let (ours, minute) = (1_800_000_000_000, 60_000);
    let mut dated = |behind_ms: u64| {
        signing.heard_at(ours - behind_ms, ours);
        ours - signing.dated(ours)
    };
    assert_eq!(dated(20_000), 0, "its own clock, near enough");
    let half = 9 * minute + minute / 2;
    let first = dated(half);
    assert!(first == 9 * minute || first == 10 * minute, "{first}");
    for off in [half - 3_000, half + 3_000, half - 15_000 + 1_000, half + 15_000 - 1_000, half] {
        assert_eq!(dated(off), first, "{off} ms behind");
    }
    assert_eq!(dated(minute), minute);
    assert_eq!(dated(0), 0, "set right, it is its own again");
}

#[test]
fn reads_the_date_a_server_writes() {
    assert_eq!(http_date_ms("Sun, 06 Nov 1994 08:49:37 GMT"), Some(784_111_777_000));
    assert_eq!(http_date_ms("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
    assert_eq!(http_date_ms("Fri, 11 Dec 2026 17:51:58 GMT"), Some(1_797_011_518_000));
    assert_eq!(http_date_ms("Tue, 29 Feb 2028 12:00:00 GMT"), Some(1_835_438_400_000));
    for not_one in [
        "",
        "Sunday, 06-Nov-94 08:49:37 GMT",
        "Sun Nov  6 08:49:37 1994",
        "Sun, 06 Nov 1994 08:49:37 UTC",
        "Sun, 06 Nob 1994 08:49:37 GMT",
        "Sun, 06 Nov 1994 24:49:37 GMT",
        "Sun, 32 Nov 1994 08:49:37 GMT",
        "Sun, 06 Nov 1994 08:49 GMT",
        "Sun, 06 Nov 1994 08:49:37 GMT extra",
    ] {
        assert_eq!(http_date_ms(not_one), None, "{not_one:?}");
    }
}

#[test]
fn takes_the_time_from_an_answers_date_header() {
    let dir = weft_testkit::TempDir::new("agent-call-date");
    let signing = CallSigning::at(dir.path());
    let mut headers = ureq::http::HeaderMap::new();
    headers.insert("date", "Thu, 01 Jan 1970 00:00:00 GMT".parse().unwrap());
    signing.heard(&headers);
    assert!(signing.now_ms(local_ms()) < 60_000, "1970, as the control plane said");
}
