//! A watermark that is there and cannot be read (`CronUnreadMC`).

use weft_testkit::{TempDir, traced};

use super::*;
use crate::kept_file::tests::unreadable;

fn at_minute(minute: u64) -> Timestamp {
    Timestamp::from_millis(minute * 60_000 + 7_000)
}

#[test]
fn a_watermark_that_cannot_be_read_runs_no_cron_at_that_check_and_the_next_minute_runs_as_usual() {
    let data = TempDir::new("agent-crons-unread");
    let crons = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
    let window = crons.window(at_minute(100)).unwrap();
    crons.take(&RoutingTable::default(), window).unwrap();
    unreadable(&data.path().join(WATERMARK));

    let (window, events) = traced(|| crons.window(at_minute(100)));

    // CronUnreadMC.must-fail is the version that takes it for none, and calls the minute again.
    assert_eq!(window, None, "minute 100 may have been called already");
    let [event] = events.as_slice() else { panic!("one line: {events:?}") };
    assert_eq!(event.level.as_str(), "ERROR");
    assert!(event.fields.get("error").is_some_and(|why| why.contains("symbolic links")), "{event:?}");
    let restarted = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
    assert_eq!(restarted.window(at_minute(100)), None, "written anew");
    assert_eq!(restarted.window(at_minute(101)), Some((100, 101)));
}
