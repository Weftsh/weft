//! Where build tools come from lets go of a connection nothing was asked on for a while, and may do so just as the
//! next download is asked for: a build then fails with "Connection reset by peer".

use weft_testkit::closing::Closing;

use super::Fetcher;

#[test]
fn downloads_on_no_connection_the_other_side_may_be_closing() {
    let host = Closing::after(1, "[]");
    let fetcher = Fetcher::new(None).unwrap();
    for name in ["index.json", "SHASUMS256.txt"] {
        assert_eq!(fetcher.must(&format!("{}/{name}", host.url), name).unwrap(), b"[]");
    }
    assert_eq!(host.arrived(), ["GET /index.json", "GET /SHASUMS256.txt"]);
}
