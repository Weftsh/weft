//! `error-tracking.feature`: a request the control plane cannot answer, the lines it writes for it and what PostHog is
//! told of it.

use cucumber::{given, then, when};
use tower::ServiceExt;
use weft_adapter_fakes::RecordingAnalytics;
use weft_testkit::{TracedEvent, traced_through};

use crate::world::{TOKEN, Weft};

/// Why the domains in memory say they do not answer.
const WHY: &str = "the fake domains were told to fail";

#[derive(Debug, Default)]
pub(crate) struct Errors {
    posthog: RecordingAnalytics,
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
}

#[given("the control plane sends its errors to PostHog")]
fn sends_its_errors(world: &mut Weft) {
    let state = world.control_plane.take().expect("the control plane is not running");
    world.control_plane = Some(Box::new(state.with_analytics(world.errors.posthog.clone())));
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
    let (response, lines) = traced_through(weft_control_plane::router(state).oneshot(request)).await;
    world.errors.status = response.unwrap().status().as_u16();
    world.errors.lines = lines;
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
    // It is sent on the side of the request.
    let sent = async {
        loop {
            let sent = world.errors.posthog.captured();
            if let Some(error) = sent.into_iter().find(|event| event.event == "$exception") {
                return error;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    let error = tokio::time::timeout(std::time::Duration::from_secs(10), sent).await.expect("no $exception");
    assert_eq!(error.properties["request_id"], id);
    assert!(!format!("{error:?}").contains(WHY), "{error:?}");
}

#[then(regex = r#"^the request id is not "([^"]+)"$"#)]
fn the_id_is_not(world: &mut Weft, called: String) {
    let (_, id) = world.errors.line();
    assert!(id.starts_with("req_") && id != called, "{id}");
}
