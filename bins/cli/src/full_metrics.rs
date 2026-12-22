//! `weft metrics --full` (decision 0099): a project's full metrics, read from each server's router through the link
//! the control plane signs for it, and added up: the period's totals, its busiest routes and its slowest requests.
//! With `--json`, the links and what was read from them.

use std::io::{Read, Write};

use serde::Serialize;
use weft_contracts::{ApiError, ErrorCode, FullMetrics, LONGEST_METRICS_MINUTES, RouterLink, RouterLinks};
use weft_domain::{MinuteTotals, Timestamp};
use weft_ports::{MOST_ANSWER, read_at_most};

use crate::client::segment;
use crate::metrics::{bytes, latency};
use crate::{Cli, Command, Open, connect, link};

/// What `--json` prints.
#[derive(Debug, Serialize)]
struct Printed {
    links: Vec<RouterLink>,
    metrics: Option<FullMetrics>,
}

/// `weft metrics <project> --full`.
pub(crate) fn run(
    cli: &Cli,
    env: &impl Fn(&str) -> Option<String>,
    open: Open<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let Command::Metrics { project, minutes, .. } = &cli.command else { return 2 };
    let minutes = (*minutes).clamp(1, LONGEST_METRICS_MINUTES);
    let read = link::project_or_linked(project.clone(), &link::folder(env)).and_then(|project| {
        let client = connect(cli, env)?;
        let links: RouterLinks = client.get(&format!("/v1/projects/{}/metrics/full", segment(&project)))?;
        full(&project, links, minutes, cli.json, open, out, err)
    });
    match read {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(err, "error: {}", error.message);
            error.code.exit_code()
        }
    }
}

/// Reads every link, adds up what the servers answered and prints it. A server whose link could not be read is
/// named, and what the others answered is printed all the same.
fn full(
    project: &str,
    links: RouterLinks,
    minutes: u64,
    json: bool,
    open: Open<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), ApiError> {
    if links.links.is_empty() && !json {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("no server routes an app of {project}, so none keeps its metrics"),
        ));
    }
    let mut failed = Vec::new();
    let mut read = Vec::new();
    for link in &links.links {
        match open(&format!("{}&minutes={minutes}", link.url)).and_then(parse) {
            Ok(metrics) => read.push(metrics),
            Err(why) => failed.push(format!("{}: {why}", link.server)),
        }
    }
    let servers = read.len();
    let metrics = read.into_iter().reduce(FullMetrics::plus);
    // With no server read there is nothing to say of what was counted: the servers below say why.
    let printed = if json {
        Some(serde_json::to_string_pretty(&Printed { links: links.links, metrics }).unwrap_or_default())
    } else {
        (servers > 0).then(|| text(project, minutes, servers, metrics.as_ref()))
    };
    if let Some(printed) = printed {
        writeln!(out, "{printed}").map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?;
    }
    for failure in &failed {
        let _ = writeln!(err, "{failure}");
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(ApiError::new(ErrorCode::Unavailable, "the metrics lack what the servers above keep"))
    }
}

fn parse(body: Box<dyn Read + Send>) -> Result<FullMetrics, String> {
    let text = read_at_most(body, MOST_ANSWER).map_err(|e| format!("its answer was not read: {e}"))?;
    serde_json::from_slice(&text).map_err(|_| "its router answered something other than metrics".to_owned())
}

/// The period's totals on one line, then its busiest routes and its slowest requests.
pub(crate) fn text(project: &str, minutes: u64, servers: usize, metrics: Option<&FullMetrics>) -> String {
    let window = window(minutes);
    let from = if servers == 1 { "1 server".to_owned() } else { format!("{servers} servers") };
    let Some(metrics) = metrics.filter(|m| !m.points.is_empty()) else {
        return format!("Nothing counted for {project} in {window} on its servers ({from} read).");
    };
    let all = metrics.totals();
    let mut lines = vec![
        format!("{project}, {window}, from {from}: {}, {} sent", requests(&all), bytes(all.bytes_out)),
        String::new(),
        "Busiest routes".to_owned(),
        format!("{:>8}  {:>5}  {:>5}  {:>8}  {:>8}  ROUTE", "REQUESTS", "4XX", "5XX", "P50", "P95"),
    ];
    lines.extend(metrics.routes.iter().map(|route| {
        let t = &route.totals;
        let (p50, p95) = (latency(t.p50_us, t.requests), latency(t.p95_us, t.requests));
        format!(
            "{:>8}  {:>5}  {:>5}  {p50:>8}  {p95:>8}  {}",
            t.requests, t.client_errors, t.server_errors, route.route
        )
    }));
    lines.extend([String::new(), "Slowest requests".to_owned()]);
    lines.push(format!("{:<14}  {:>8}  {:>6}  REQUEST", "UTC", "TIME", "STATUS"));
    lines.extend(metrics.slowest.iter().map(|slow| {
        let at = Timestamp::from_millis(slow.at).iso8601();
        let at = at.get(5..19).unwrap_or_default().replace('T', " ");
        let took = latency(slow.micros, 1);
        format!("{at:<14}  {took:>8}  {:>6}  {} {}", slow.status, slow.method, slow.path)
    }));
    lines.join("\n")
}

fn requests(all: &MinuteTotals) -> String {
    let count = if all.requests == 1 { "1 request".to_owned() } else { format!("{} requests", all.requests) };
    format!(
        "{count} ({} 2xx, {} 3xx, {} 4xx, {} 5xx)",
        all.ok, all.redirects, all.client_errors, all.server_errors
    )
}

/// `the last 60 minutes`, `the last day`, `the last 7 days`.
fn window(minutes: u64) -> String {
    match minutes {
        1 => "the last minute".to_owned(),
        1_440 => "the last day".to_owned(),
        _ if minutes.is_multiple_of(1_440) => format!("the last {} days", minutes / 1_440),
        _ => format!("the last {minutes} minutes"),
    }
}

#[cfg(test)]
#[path = "full_metrics_tests.rs"]
mod tests;
