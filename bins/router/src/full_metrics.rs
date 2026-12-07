//! A project's full metrics (decision 0099), answered at `/.weft/metrics?grant=…&minutes=N` on a host this server
//! routes, to a grant the control plane signed for that host: JSON, the period's points, busiest routes and slowest
//! requests, from the minutes kept on this server and those not yet kept. Anything else is the answer a project with
//! no app here gets. Any page may read it (the grant in its address is what opens it), and since the grant is in the
//! address, the answer is never stored and sends no referrer.

use axum::body::Body;
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::{DEFAULT_METRICS_MINUTES, Kept, LONGEST_METRICS_MINUTES, metrics_step};

use crate::proxy::plain as text;
use crate::state::RouterState;

/// The answer to `method` on `uri`, asked on `host`, which routes `project`.
pub(crate) async fn answer(
    state: &RouterState,
    host: &str,
    project: &str,
    method: &Method,
    uri: &Uri,
) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return text(StatusCode::METHOD_NOT_ALLOWED, "metrics answer GET and HEAD only");
    }
    let Some(project) = crate::whole_log::granted(state, host, project, uri, Kept::Metrics) else {
        return text(StatusCode::NOT_FOUND, "No such metrics here.");
    };
    let minutes = crate::preview::query(uri, "minutes")
        .and_then(|minutes| minutes.parse::<u64>().ok())
        .unwrap_or(DEFAULT_METRICS_MINUTES)
        .clamp(1, LONGEST_METRICS_MINUTES);
    let to = state.clock.now().as_millis();
    let from = to.saturating_sub(minutes * 60_000);
    // Memory first: a minute kept between the two reads is then found in its file.
    let memory = state.meter.unkept(project.as_str());
    let data_dir = state.data_dir().to_path_buf();
    let read = tokio::task::spawn_blocking(move || {
        let files = crate::kept_metrics::read(&data_dir, &project, from);
        let kept = crate::kept_metrics::together(files, memory);
        serde_json::to_vec(&crate::kept_minute::full(kept, from, to, metrics_step(minutes)))
    });
    let Ok(Ok(json)) = read.await else {
        return text(StatusCode::INTERNAL_SERVER_ERROR, "the metrics could not be read");
    };
    let body = if method == Method::HEAD { Body::empty() } else { Body::from(json) };
    let mut response = (StatusCode::OK, body).into_response();
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    response
}

#[cfg(test)]
#[path = "full_metrics_tests.rs"]
mod tests;
