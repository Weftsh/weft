//! Google lets go of a connection nothing was asked on for a while, and may do so just as the next call arrives:
//! an app's address would then go unchecked.

use weft_testkit::closing::Closing;

use super::*;

#[test]
fn asks_on_no_connection_web_risk_may_be_closing() {
    let google = Closing::after(1, "{}");
    let risk = WebRisk::at(&google.url, "a-key", &Trust::default());
    risk.inner.search("https://one.weft.test/").expect("the first address");
    risk.inner.search("https://two.weft.test/").expect("the second");
    assert_eq!(google.arrived().len(), 2, "each call arrived once: {:?}", google.arrived());
}
