//! The report page (decision 0089): anyone, with no account, reports an app this control plane serves by its address,
//! from the form at `/report` or a program posting JSON there. It is outside the contract: it is no team's operation,
//! and the operator reads what comes in with `weft abuse`. Only a control plane open to sign-up serves it, since only
//! there is anyone's app on its domains; any other answers 404. Nothing a reporter sends is trusted: every field is
//! checked and held to a length, and reports of one project for one reason count as one while open, so a flood of
//! them adds no rows.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;
use weft_application::{AbuseError, RawReport};
use weft_contracts::ErrorCode;
use weft_domain::abuse::{CONTACT_MAX, DETAILS_MAX, ReportReason};

use super::failure::Failure;
use super::pages::{escape, form_field, page};
use crate::state::{AppState, Stores};

/// A report as a program sends it.
#[derive(Debug, Deserialize)]
pub(super) struct Sent {
    address: String,
    reason: String,
    #[serde(default)]
    details: String,
    #[serde(default)]
    contact: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Prefill {
    address: Option<String>,
}

/// `GET /report`: the form, with the address filled in when the link gave one (`?address=`).
pub(super) async fn form<S: Stores>(
    State(state): State<AppState<S>>,
    Query(prefill): Query<Prefill>,
) -> Response {
    if !state.open_sign_up {
        return not_here();
    }
    let blank = Sent {
        address: prefill.address.unwrap_or_default(),
        reason: String::new(),
        details: String::new(),
        contact: None,
    };
    Html(page("Report an app", &form_body(&blank, None))).into_response()
}

/// `POST /report`: a form's fields, or JSON from a program, which is answered in JSON.
pub(super) async fn send<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: String,
) -> Response {
    if !state.open_sign_up {
        return not_here();
    }
    let json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim_start().starts_with("application/json"));
    if json {
        return match serde_json::from_str::<Sent>(&body) {
            Ok(sent) => match take(&state, &sent).await {
                Ok(()) => (StatusCode::CREATED, Json(json!({ "taken": true }))).into_response(),
                Err(error) => Failure::from(error).into_response(),
            },
            Err(error) => {
                Failure::new(ErrorCode::InvalidInput, format!("not a report: {error}")).into_response()
            }
        };
    }
    let field = |name: &str| form_field(&body, name).unwrap_or_default();
    let contact = Some(field("contact")).filter(|c| !c.trim().is_empty());
    let sent =
        Sent { address: field("address"), reason: field("reason"), details: field("details"), contact };
    match take(&state, &sent).await {
        Ok(()) => Html(page("Thank you", THANKS)).into_response(),
        Err(error @ AbuseError::Unavailable(_)) => {
            let body = format!("<p>{}. Try again in a minute.</p>", escape(&error.to_string()));
            (StatusCode::SERVICE_UNAVAILABLE, Html(page("Not sent", &body))).into_response()
        }
        Err(error) => (
            StatusCode::BAD_REQUEST,
            Html(page("Report an app", &form_body(&sent, Some(&error.to_string())))),
        )
            .into_response(),
    }
}

async fn take<S: Stores>(state: &AppState<S>, sent: &Sent) -> Result<(), AbuseError> {
    let raw = RawReport {
        address: &sent.address,
        reason: &sent.reason,
        details: &sent.details,
        contact: sent.contact.as_deref(),
    };
    // A report about a project already taken down is answered as taken: there is nothing more to do.
    state.abuse_reports().report(raw).await.map(|_| ())
}

const THANKS: &str = "<p>This control plane's operator reads what is reported, the latest of each app first. An app \
                      found to be phishing or spreading malware is taken down: its address stops working, and its \
                      team is told why.</p>";

fn not_here() -> Response {
    Failure::new(ErrorCode::NotFound, "this control plane takes no reports").into_response()
}

/// The form, filled in with what was sent, and what was wrong with it, if anything.
fn form_body(sent: &Sent, wrong: Option<&str>) -> String {
    let wrong = wrong
        .map_or_else(String::new, |why| format!("<p class=\"wrong\" role=\"alert\">{}</p>", escape(why)));
    let chosen = ReportReason::parse(&sent.reason);
    let reasons: String = ReportReason::ALL
        .iter()
        .map(|reason| {
            let checked = if chosen == Some(*reason) { " checked" } else { "" };
            format!(
                "<label><input type=\"radio\" name=\"reason\" value=\"{}\" required{checked}> {}</label>",
                reason.as_str(),
                escape(reason.offered_as())
            )
        })
        .collect();
    format!(
        "<p>Report an app on this control plane that is phishing, spreading malware or sending spam. You need no \
         account, and the operator is shown what you write.</p>{wrong}\
         <form method=\"post\" action=\"/report\">\
         <label>Its address<input name=\"address\" required autocomplete=\"off\" placeholder=\"https://shop.example.com/login\" value=\"{address}\"></label>\
         <fieldset><legend>What is wrong with it</legend>{reasons}</fieldset>\
         <label>What you saw<textarea name=\"details\" rows=\"4\" maxlength=\"{DETAILS_MAX}\">{details}</textarea></label>\
         <label>Where to answer you, if you want an answer<input name=\"contact\" type=\"email\" maxlength=\"{CONTACT_MAX}\" value=\"{contact}\"></label>\
         <button type=\"submit\">Send the report</button></form>",
        address = escape(&sent.address),
        details = escape(&sent.details),
        contact = escape(sent.contact.as_deref().unwrap_or_default()),
    )
}
