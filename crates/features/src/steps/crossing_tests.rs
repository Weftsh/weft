//! That each server's table has its own minute in `both servers refresh their routes`, by a clock of the test's own.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::{FIRST, SECOND, WITHIN, tables_name_calls};

/// The table of a server that names a call `after` that many seconds, and is empty until then.
fn table(since: Instant, after: u64) -> Value {
    if since.elapsed() < Duration::from_secs(after) {
        return Value::Null;
    }
    let servers = [FIRST, SECOND].map(|id| json!({ "id": id, "router_key": "key" }));
    json!({ "calls": { "servers": servers, "apps": [{ "server": SECOND }] } })
}

#[tokio::test(start_paused = true)]
async fn tables_that_each_come_within_a_minute_are_waited_for_however_long_both_take() {
    let since = Instant::now();
    let said = tables_name_calls(|id| table(since, if id == FIRST { 40 } else { 80 })).await;
    assert_eq!(said, Ok(()));
    assert_eq!(since.elapsed().as_secs(), 80);
}

#[tokio::test(start_paused = true)]
async fn a_table_that_never_names_a_call_fails_the_step_a_minute_after_the_other_did() {
    let since = Instant::now();
    let said = tables_name_calls(|id| table(since, if id == FIRST { 40 } else { u64::MAX })).await;
    assert_eq!(said, Err("srv_2's table names no call across servers: null".to_owned()));
    assert_eq!(since.elapsed().as_secs(), 40 + WITHIN.as_secs());
}
