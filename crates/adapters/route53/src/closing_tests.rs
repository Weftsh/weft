//! Route 53 lets go of a connection nothing was asked on for a while, and may do so just as the next call arrives:
//! nobody would know then whether the change was made.

use weft_testkit::closing::Closing;

use super::*;
use crate::stand_in::{KEY_ID, key};

const DONE: &str = "<Done></Done>";
const RECORDS: &str = "/2013-04-01/hostedzone/Z7/rrset/";

#[test]
fn asks_on_no_connection_the_provider_may_be_closing() {
    let vendor = Closing::after(1, DONE);
    let api = Api::at(&vendor.url, key(KEY_ID), &Trust::default());
    api.get(RECORDS, &[]).expect("the records");
    api.post(RECORDS, "<Change></Change>").expect("the change");
    assert_eq!(vendor.arrived(), [format!("GET {RECORDS}"), format!("POST {RECORDS}")]);
}

/// A change that was lost may have been made: whoever asked reads the zone again, and nothing is sent twice by itself.
#[test]
fn a_call_lost_on_the_way_is_not_sent_again() {
    let vendor = Closing::after(0, DONE);
    let lost = Api::at(&vendor.url, key(KEY_ID), &Trust::default()).post(RECORDS, "<Change></Change>");
    assert!(matches!(lost, Err(DnsError::Unavailable(_))), "{lost:?}");
    assert_eq!(vendor.arrived(), [format!("POST {RECORDS}")]);
}
