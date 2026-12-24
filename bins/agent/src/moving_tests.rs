//! What the agent's log says as it goes back from a release.

use std::os::unix::fs::symlink;
use std::sync::Arc;

use weft_adapter_fakes::MemoryRuntime;
use weft_testkit::{TempDir, traced};

use super::*;

#[test]
fn a_release_it_went_back_from_is_a_warning_that_names_it_and_why_in_fields() {
    let data = TempDir::new("agent-went-back-said");
    let releases = data.path().join("releases");
    for version in ["1.3.0", "1.4.0"] {
        std::fs::create_dir_all(releases.join(version)).unwrap();
    }
    symlink("1.4.0", releases.join("current")).unwrap();
    symlink("1.3.0", releases.join("previous")).unwrap();
    std::fs::write(releases.join("trial"), "1.4.0\n1\n").unwrap();
    let agent = crate::tests::stranded(&data, Arc::new(MemoryRuntime::default()))
        .with_releases(Releases::new(data.path(), None, None));

    let long_ago = Instant::now().checked_sub(TRIAL_REACH).unwrap();
    let (stops, events) = traced(|| agent.give_up_on_trial(long_ago));

    assert!(stops, "systemd starts 1.3.0");
    let [event] = events.as_slice() else { panic!("one line: {events:?}") };
    assert_eq!((event.level.as_str(), event.message()), ("WARN", "went back from a release"));
    assert_eq!(event.fields.get("version").map(String::as_str), Some("1.4.0"));
    assert_eq!(event.fields.get("error").map(String::as_str), Some(UNANSWERED));
}
