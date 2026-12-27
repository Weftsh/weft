//! `servers.feature`: a team that has a server send the lines of Weft's own agent and router to whoever runs the control
//! plane (`weft servers weft-logs`, decision 0939), and the lines PostHog has of it.

use cucumber::{given, then, when};
use serde_json::json;
use weft_control_plane::{posthog_logs, server_lines::ServerLines};
use weft_domain::log_line::{FieldValue, LeavingLine};

use super::comes_to::comes_to;
use super::https::ANSWERED_WITHIN;
use super::placement::agent_call;
use crate::world::Weft;

/// The control plane started again with `WEFT_POSTHOG_LOGS=1`, on an address of its own and with the same state.
#[given("the control plane sends its own log lines to PostHog")]
async fn sends_its_lines(world: &mut Weft) {
    let state = world.control_plane.take().expect("the control plane is not running");
    let (lines, kept) = ServerLines::taken_from(tracing::Level::WARN);
    let state = state.with_server_lines(lines);
    tokio::spawn(posthog_logs::send_on(kept, world.errors.posthog_logs.clone()));
    let listener = super::down::listener();
    world.api = Some(format!("http://{}", listener.local_addr().unwrap()));
    world.serving = Some(super::down::serve(listener, state.clone()));
    world.control_plane = Some(Box::new(state));
}

#[when(regex = r#"^(srv_\S+)'s agent sends the line "([^"]+)" of its own$"#)]
async fn sends_a_line(world: &mut Weft, server: String, message: String) {
    let line = json!({"at": 900, "level": "warn", "module": "weft_agent::freeze", "message": message});
    let batch = json!({"server": server, "program": "agent", "release": "0.1.20", "lines": [line]});
    agent_call(world, "POST", "/v1/agent/weft-lines".to_owned(), Some(batch)).await;
}

/// Lines leave in the order they came, so one that should not have left would be there before the last of these.
#[then(regex = r#"^PostHog has the lines "([^"]+)" and "([^"]+)" of (srv_\S+), and no other$"#)]
async fn has_the_lines(world: &mut Weft, first: String, last: String, server: String) {
    let posthog = &world.errors.posthog_logs;
    let has = |lines: &[LeavingLine], message: &str| lines.iter().any(|line| line.message() == message);
    comes_to(ANSWERED_WITHIN, "PostHog's log lines", async || posthog.sent(), |sent| has(sent, &last)).await;
    let sent = posthog.sent();
    assert_eq!(sent.iter().map(LeavingLine::message).collect::<Vec<_>>(), [first, last]);
    for line in &sent {
        assert!(line.fields().contains(&("server", FieldValue::Text(server.clone()))), "{line:?}");
    }
}
