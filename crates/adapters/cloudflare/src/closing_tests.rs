//! Cloudflare lets go of a connection nothing was asked on for a while, and may do so just as the next call arrives:
//! nobody would know then whether the record was made.

use weft_testkit::closing::Closing;

use super::*;

const DONE: &str = r#"{"success":true,"result":{}}"#;
const RECORDS: &str = "/zones/7/dns_records";

fn record() -> serde_json::Value {
    serde_json::json!({ "type": "A", "name": "shop", "content": "203.0.113.7" })
}

#[test]
fn asks_on_no_connection_the_provider_may_be_closing() {
    let vendor = Closing::after(1, DONE);
    let api = Api::at(&vendor.url, "the-operators-token", &Trust::default());
    api.call(Call::Get(&[]), RECORDS, &[]).expect("the records");
    api.call(Call::Post(&record()), RECORDS, &[]).expect("the new record");
    assert_eq!(vendor.arrived(), [format!("GET {RECORDS}"), format!("POST {RECORDS}")]);
}

/// A record that was lost may have been made: whoever asked reads the zone again, and nothing is sent twice by itself.
#[test]
fn a_call_lost_on_the_way_is_not_sent_again() {
    let vendor = Closing::after(0, DONE);
    let lost = Api::at(&vendor.url, "the-operators-token", &Trust::default()).call(
        Call::Post(&record()),
        RECORDS,
        &[],
    );
    assert!(matches!(lost, Err(DnsError::Unavailable(_))), "{lost:?}");
    assert_eq!(vendor.arrived(), [format!("POST {RECORDS}")]);
}
