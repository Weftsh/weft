//! Whose word each of the three ways of sending takes for PostHog's certificate (decision 2228): Mozilla's authorities',
//! and where those refuse it, those in the file the operator named.

use std::path::PathBuf;

use weft_ports::ControlPlaneLog as _;
use weft_testkit::analytics::event;
use weft_testkit::control_plane_log::line;
use weft_testkit::own_authority::OwnAuthority;

use super::*;

/// A batch of events, an event from a thread that waits, and a batch of log lines, each sent to `url` by the
/// authorities in `file`: whether PostHog took it.
fn sent(url: &str, file: Option<PathBuf>) -> [(&'static str, bool); 3] {
    let posthog = PostHog::new(url, "phc_test", &Trust::new(file));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    [
        ("capture", runtime.block_on(posthog.capture(vec![event("signed_in")])).is_ok()),
        ("send_blocking", posthog.send_blocking(&[event(EXCEPTION)], CALL_LIMIT)),
        ("log lines", runtime.block_on(posthog.send(vec![line("said")])).is_ok()),
    ]
}

#[test]
fn each_way_of_sending_arrives_once_by_the_authority_the_operator_named() {
    let posthog = OwnAuthority::start(|_| (200, "{}"));
    let sent = sent(&posthog.url, Some(posthog.file()));
    assert_eq!(sent, [("capture", true), ("send_blocking", true), ("log lines", true)]);
    assert_eq!(posthog.reached(), ["POST /batch/", "POST /batch/", "POST /i/v1/logs"]);
}

#[test]
fn each_way_of_sending_is_refused_without_that_authority_and_posthog_hears_nothing() {
    let (posthog, another) = (OwnAuthority::start(|_| (200, "{}")), OwnAuthority::start(|_| (200, "{}")));
    let missing = another.file().with_file_name("missing.pem");
    for file in [None, Some(another.file()), Some(missing)] {
        let sent = sent(&posthog.url, file.clone());
        assert_eq!(sent, [("capture", false), ("send_blocking", false), ("log lines", false)], "{file:?}");
    }
    assert_eq!(posthog.reached(), [""; 0]);
}
