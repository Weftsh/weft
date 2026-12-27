//! `error-tracking.feature`: a request the control plane cannot answer, the lines it writes for it and what PostHog is
//! told of it.

use cucumber::{given, then, when};
use tower::ServiceExt;
use tracing::instrument::WithSubscriber;
use weft_adapter_fakes::{RecordingAnalytics, RecordingControlPlaneLog};
use weft_control_plane::config::PostHogSettings;
use weft_control_plane::{posthog_log_settings, posthog_logs, telemetry};
use weft_domain::Captured;
use weft_domain::log_line::FieldValue;
use weft_testkit::{TracedEvent, traced_through};

use super::comes_to::comes_to;
use super::https::ANSWERED_WITHIN;
use crate::world::{TOKEN, Weft};

/// Why the domains in memory say they do not answer.
const WHY: &str = "the fake domains were told to fail";

#[derive(Debug, Default)]
pub(crate) struct Errors {
    posthog: RecordingAnalytics,
    /// `WEFT_POSTHOG_LOGS`, once a scenario set it, and the lines PostHog got.
    logs_setting: Option<String>,
    pub(super) posthog_logs: RecordingControlPlaneLog,
    /// What the server's agent keeps of its own lines, once a scenario has it send them.
    pub(super) agents_lines: Option<weft_agent::LinesLeaving>,
    status: u16,
    lines: Vec<TracedEvent>,
}

impl Errors {
    /// The one line that says a request failed, and the id of the request it was written for.
    fn line(&self) -> (&TracedEvent, &str) {
        let failed: Vec<_> = self.lines.iter().filter(|line| line.level == "ERROR").collect();
        let [line] = failed.as_slice() else { panic!("one line at error: {:?}", self.lines) };
        let request = line.span("request").unwrap_or_else(|| panic!("in no request: {line:?}"));
        (line, &request.fields["id"])
    }

    async fn exception(&self) -> Captured {
        self.event("$exception").await
    }

    /// The event of this name that PostHog has. It is sent on the side of the request.
    pub(crate) async fn event(&self, name: &str) -> Captured {
        let named = |sent: &[Captured]| sent.iter().find(|event| event.event == name).cloned();
        let sent = async || self.posthog.captured();
        let place = format!("PostHog's events, {name} among them,");
        comes_to(ANSWERED_WITHIN, &place, sent, |sent| named(sent).is_some()).await;
        named(&self.posthog.captured()).expect("PostHog keeps what it was sent")
    }
}

#[given("the control plane sends its errors to PostHog")]
fn sends_its_errors(world: &mut Weft) {
    let state = world.control_plane.take().expect("the control plane is not running");
    world.control_plane = Some(Box::new(state.with_analytics(world.errors.posthog.clone())));
}

#[given(regex = r#"^the operator set WEFT_POSTHOG_LOGS to "([^"]*)"$"#)]
fn set_the_logs(world: &mut Weft, value: String) {
    world.errors.logs_setting = Some(value);
}

#[given("the database no longer answers for domains")]
fn no_longer_answers(world: &mut Weft) {
    world.control_plane.as_ref().expect("the control plane is not running").custom_domains.fail(true);
}

/// Asked of the control plane in this task, where what it writes can be told from every other scenario's.
#[when(regex = r#"^a program asks for the domains of (\S+), calling its request "([^"]+)"$"#)]
async fn asks_for_the_domains(world: &mut Weft, project: String, called: String) {
    let state = *world.control_plane.clone().expect("the control plane is not running");
    let request = axum::http::Request::builder()
        .uri(format!("/v1/projects/{project}/domains"))
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("x-request-id", called)
        .body(axum::body::Body::empty())
        .unwrap();
    let asked = weft_control_plane::router(state).oneshot(request);
    let response = if let Some(value) = &world.errors.logs_setting {
        // Through the control plane's own subscriber, as its settings have it.
        let posthog = PostHogSettings { host: "https://us.i.posthog.com".to_owned(), key: "phc".to_owned() };
        let get = |name: &str| (name == "WEFT_POSTHOG_LOGS").then(|| value.clone());
        let level = posthog_log_settings::sent_from(Some(&posthog), get).unwrap();
        let (subscriber, _telemetry, logs) = telemetry::subscriber();
        let kept = level.and_then(|level| logs.on(level));
        drop(logs);
        let response = asked.with_subscriber(subscriber).await;
        if let Some(kept) = kept {
            posthog_logs::send_on(kept, world.errors.posthog_logs.clone()).await;
        }
        response
    } else {
        let (response, lines) = traced_through(asked).await;
        world.errors.lines = lines;
        response
    };
    world.errors.status = response.unwrap().status().as_u16();
}

#[then(regex = r"^the program is answered (\d+)$")]
fn is_answered(world: &mut Weft, status: u16) {
    assert_eq!(world.errors.status, status);
}

#[then("the log has one line for it, which says why")]
fn one_line_says_why(world: &mut Weft) {
    let (line, _) = world.errors.line();
    assert!(line.fields["error"].contains(WHY), "{line:?}");
    assert_eq!(line.fields["route"], "/v1/projects/{name}/domains");
    assert_eq!(line.fields["status"], "503");
}

#[then("PostHog has the error with the same request id, and not why")]
async fn posthog_has_the_same_id(world: &mut Weft) {
    let (_, id) = world.errors.line();
    let error = world.errors.exception().await;
    assert_eq!(error.properties["request_id"].as_str(), id);
    assert!(!format!("{error:?}").contains(WHY), "{error:?}");
}

#[then(regex = r#"^the request id is not "([^"]+)"$"#)]
fn the_id_is_not(world: &mut Weft, called: String) {
    let (_, id) = world.errors.line();
    assert!(id.starts_with("req_") && id != called, "{id}");
}

#[then("PostHog has the error, and a log line with the same request id that says why")]
async fn posthog_has_the_line(world: &mut Weft) {
    let error = world.errors.exception().await;
    let sent = world.errors.posthog_logs.sent();
    let [line] = sent.as_slice() else { panic!("one line: {sent:?}") };
    assert_eq!(line.request_id(), Some(error.properties["request_id"].as_str()));
    let why = line.fields().iter().find(|(name, _)| *name == "error").map(|(_, why)| why);
    assert!(matches!(why, Some(FieldValue::Text(why)) if why.contains(WHY)), "{line:?}");
}

#[then("PostHog has the error, and no log line")]
async fn posthog_has_no_line(world: &mut Weft) {
    world.errors.exception().await;
    assert_eq!(world.errors.posthog_logs.sent(), []);
}
