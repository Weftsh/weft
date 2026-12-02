//! Cron calls on this server (`weft_application::crons`, `specs/tla/CronFiring.tla`).
//!
//! Once a minute the agent reads the routing table, finds the production builds on this server, and calls
//! each cron whose time came round, through the router beside it: a GET to the cron's path on the
//! production host, as `vercel-cron/1.0`, with `Authorization: Bearer <CRON_SECRET>` when the revision has
//! that variable. The watermark (the last minute covered) is written to `<data>/crons.json` before any call
//! is made, so a restart never calls a minute twice.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use weft_application::{DueCron, Production, due_crons, minute_of, window};
use weft_contracts::{RouteEnvironment, RoutingTable};
use weft_domain::{DeploySpec, Timestamp};

const WATERMARK: &str = "crons.json";
/// How long a cron's call may take: Vercel's longest function duration.
const CALL_LIMIT: Duration = Duration::from_secs(800);

#[derive(Debug, Serialize, Deserialize)]
struct Watermark {
    /// The last minute covered, counted from the Unix epoch.
    covered_through: u64,
}

pub(crate) struct Crons {
    data_dir: PathBuf,
    /// The router beside this agent: `http://127.0.0.1:8080`.
    router: String,
    http: ureq::Agent,
}

impl Crons {
    pub(crate) fn new(data_dir: PathBuf, router: &str) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(CALL_LIMIT))
            .build()
            .into();
        Self { data_dir, router: router.trim_end_matches('/').to_owned(), http }
    }

    /// The minutes a check at `now` covers, or `None` when this minute is covered already.
    pub(crate) fn window(&self, now: Timestamp) -> Option<(u64, u64)> {
        let mark = std::fs::read(self.data_dir.join(WATERMARK))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Watermark>(&bytes).ok())
            .map(|w| w.covered_through);
        window(mark, minute_of(now))
    }

    /// Moves the watermark to the end of `window`, then says which crons are due in it. If the watermark
    /// cannot be written, nothing is due: better a missed call than one made twice.
    pub(crate) fn take(
        &self,
        table: &RoutingTable,
        (after, through): (u64, u64),
    ) -> Result<Vec<DueCron>, String> {
        let json = serde_json::to_vec(&Watermark { covered_through: through }).map_err(|e| e.to_string())?;
        let temp = self.data_dir.join(format!(".{WATERMARK}.tmp"));
        std::fs::write(&temp, json)
            .and_then(|()| std::fs::rename(&temp, self.data_dir.join(WATERMARK)))
            .map_err(|e| format!("cannot write {WATERMARK}, so no cron runs: {e}"))?;
        let specs = self.production_here(table);
        let production =
            specs.iter().map(|(project, revision, host, spec)| Production { project, revision, host, spec });
        Ok(due_crons(production, after, through))
    }

    /// Calls one cron and says how it went, in a line for the project's logs.
    pub(crate) fn call(&self, due: &DueCron, secret: Option<&str>) -> String {
        let started = Instant::now();
        let mut request = self
            .http
            .get(format!("{}{}", self.router, due.path))
            .header("host", &due.host)
            .header("user-agent", "vercel-cron/1.0");
        if let Some(secret) = secret {
            request = request.header("authorization", format!("Bearer {secret}"));
        }
        match request.call() {
            Ok(response) => format!(
                "GET {} answered {} in {} ms",
                due.path,
                response.status().as_u16(),
                started.elapsed().as_millis()
            ),
            Err(error) => format!("GET {} failed: {error}", due.path),
        }
    }

    /// Each project's production build, if it was built on this server, with the first host production
    /// answers on (its platform host comes before its custom domains).
    fn production_here(&self, table: &RoutingTable) -> Vec<(String, String, String, DeploySpec)> {
        let mut seen = BTreeSet::new();
        table
            .routes
            .iter()
            .filter(|route| route.environment == RouteEnvironment::Production)
            .filter(|route| seen.insert(route.project.clone()))
            .filter_map(|route| {
                let path = self
                    .data_dir
                    .join("builds")
                    .join(&route.project)
                    .join(format!("{}.deploy.json", route.revision));
                let spec: DeploySpec = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
                Some((route.project.clone(), route.revision.clone(), route.host.clone(), spec))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    fn at_minute(minute: u64) -> Timestamp {
        Timestamp::from_millis(minute * 60_000 + 7_000)
    }

    #[test]
    fn a_restarted_agent_never_covers_a_minute_twice() {
        let data = TempDir::new("agent-crons");
        let first = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
        let window = first.window(at_minute(100)).expect("a first check covers the current minute");
        assert_eq!(window, (99, 100));
        assert_eq!(first.take(&RoutingTable::default(), window), Ok(Vec::new()));
        // A restart in the same minute (CronFiringMC.must-fail-forgetful is the version that forgets).
        let restarted = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
        assert_eq!(restarted.window(at_minute(100)), None);
        assert_eq!(restarted.window(at_minute(103)), Some((100, 103)));
    }

    #[test]
    fn calls_nothing_when_the_watermark_cannot_be_written() {
        let data = TempDir::new("agent-crons");
        let crons = Crons::new(data.path().join("missing"), "http://127.0.0.1:1");
        let refused = crons.take(&RoutingTable::default(), (99, 100)).unwrap_err();
        assert!(refused.contains("no cron runs"), "{refused}");
    }
}
