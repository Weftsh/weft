//! `ControlPlaneLog` over PostHog Logs: one `POST /i/v1/logs` per batch, OTLP over HTTP, with the project's key as a
//! bearer token, never in the URL, which a proxy on the way may write down.
//!
//! It is OTLP's JSON, as PostHog's guide for Next.js sends it to the same address
//! ([Next.js logs](https://posthog.com/docs/logs/installation/nextjs)). In it a whole number of 64 bits is text.

use serde_json::{Value, json};
use weft_domain::log_line::{FieldValue, LeavingLine, Level, Program};
use weft_ports::{ControlPlaneLog, ControlPlaneLogError};

use crate::{APP, PostHog, agent};

/// The attribute that says which request a line was written for, named as on the `$exception` of that request.
const REQUEST_ID: &str = "request_id";
const NANOS_PER_MILLI: u128 = 1_000_000;

impl ControlPlaneLog for PostHog {
    async fn send(&self, lines: Vec<LeavingLine>) -> Result<(), ControlPlaneLogError> {
        if lines.is_empty() {
            return Ok(());
        }
        let (url, key, limit) =
            (format!("{}/i/v1/logs", self.host), format!("Bearer {}", self.key), self.limit);
        let sent = tokio::task::spawn_blocking(move || {
            let request = agent(limit).post(&url).header("Authorization", &key);
            request.send_json(body(&lines)).map(|response| response.status().as_u16())
        })
        .await;
        let why = match sent {
            Ok(Ok(200..=299)) => return Ok(()),
            Ok(Ok(status)) => format!("PostHog answered {status}"),
            Ok(Err(error)) => error.to_string(),
            // A panic's own words are not passed on: they could quote a line.
            Err(_) => "the call to PostHog ended before its answer".to_owned(),
        };
        Err(ControlPlaneLogError::NotTaken(why))
    }
}

/// The request's body: the lines in order, those of one release of one program together under what they come from.
fn body(lines: &[LeavingLine]) -> Value {
    let of_one_release = |lines: &[LeavingLine]| {
        let first = lines.first()?;
        Some(json!({
            "resource": { "attributes": [
                attribute("service.name", &text(service(first.program()))),
                attribute("service.version", &text(first.release())),
                attribute("product", &text(APP)),
            ] },
            "scopeLogs": [{ "logRecords": lines.iter().map(record).collect::<Vec<_>>() }],
        }))
    };
    let batches =
        lines.chunk_by(|line, next| line.program() == next.program() && line.release() == next.release());
    json!({ "resourceLogs": batches.filter_map(of_one_release).collect::<Vec<_>>() })
}

/// The program a line is from, in `service.name`.
fn service(program: Program) -> &'static str {
    match program {
        Program::ControlPlane => "weft-control-plane",
        Program::Agent => "weft-agent",
        Program::Router => "weft-router",
    }
}

/// One line as OTLP's log record.
fn record(line: &LeavingLine) -> Value {
    let (number, name) = severity(line.level());
    let mut attributes = vec![attribute("module", &text(line.module()))];
    attributes.extend(line.request_id().map(|id| attribute(REQUEST_ID, &text(id))));
    // An attribute is named once: a field that names the request too gives way to the line's own.
    let fields = line.fields().iter().filter(|(name, _)| *name != REQUEST_ID || line.request_id().is_none());
    attributes.extend(fields.map(|(name, value)| attribute(name, &field(value))));
    json!({
        "timeUnixNano": (u128::from(line.at().as_millis()) * NANOS_PER_MILLI).to_string(),
        "severityNumber": number,
        "severityText": name,
        "body": text(line.message()),
        "attributes": attributes,
    })
}

/// A level's number and name in OTLP.
fn severity(level: Level) -> (u8, &'static str) {
    match level {
        Level::Trace => (1, "TRACE"),
        Level::Debug => (5, "DEBUG"),
        Level::Info => (9, "INFO"),
        Level::Warn => (13, "WARN"),
        Level::Error => (17, "ERROR"),
    }
}

fn attribute(name: &str, value: &Value) -> Value {
    json!({ "key": name, "value": value })
}

fn text(text: &str) -> Value {
    json!({ "stringValue": text })
}

fn field(value: &FieldValue) -> Value {
    match value {
        FieldValue::Text(said) => text(said),
        FieldValue::Whole(number) => json!({ "intValue": number.to_string() }),
        FieldValue::Fraction(number) if number.is_finite() => json!({ "doubleValue": number }),
        // JSON has no number for these, and one value that cannot be read could lose the whole batch.
        FieldValue::Fraction(number) => text(&number.to_string()),
        FieldValue::Flag(flag) => json!({ "boolValue": flag }),
    }
}

#[cfg(test)]
#[path = "logs_tests.rs"]
mod tests;
