//! Background jobs on this server (decision 0057): the due jobs of the productions placed here, claimed from the
//! control plane and POSTed each on a thread of its own to the router beside the agent, as `weft-jobs/1.0`, with
//! the app's own key in `authorization` and the server's own key past the project's firewall (decision 0056).
//! Each delivery is reported, whatever came of it, and written to the project's logs. At most
//! `MOST_DELIVERING` are under way at once; a claim asks only for what there is room for.
//!
//! The control plane may hand out a job before this server has read the table that routes its app, as when the app was
//! just started again (decision 1829), put back after a takedown or moved here. The router would answer in the app's
//! place, so the delivery waits for the table first (`specs/tla/BackgroundJobs.tla`).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use weft_contracts::{
    AgentLogLine, ApiError, AssignedDelivery, HostRoute, LOCAL_KEY_FILE, LOCAL_KEY_HEADER, MOST_DELIVERING,
    RouteEnvironment,
};
use weft_domain::{DELIVERY_LEASE, DELIVERY_LIMIT};

use crate::Agent;
use crate::crons::own_key;

/// What a delivery is sent as.
pub(crate) const USER_AGENT: &str = "weft-jobs/1.0";

/// How long a delivery waits for the routing table to route its app. What the app may take then still fits in the lease.
const ROUTED_WITHIN: Duration = Duration::from_secs(20);
const _: () = assert!(ROUTED_WITHIN.as_secs() + DELIVERY_LIMIT.as_secs() < DELIVERY_LEASE.as_secs());

/// How often a delivery that waits looks at the table.
const LOOKED_AT_EVERY: Duration = Duration::from_millis(100);

pub(crate) struct Deliverer {
    data_dir: PathBuf,
    /// The router beside this agent: `http://127.0.0.1:8080`.
    router: String,
    http: ureq::Agent,
    /// `ROUTED_WITHIN`, but for a test.
    routed_within: Duration,
    /// How many deliveries are under way.
    under_way: AtomicUsize,
}

impl Deliverer {
    pub(crate) fn new(data_dir: PathBuf, router: &str) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(DELIVERY_LIMIT))
            // The router beside this agent keeps an idle connection for 30 seconds (`bins/router/src/waits.rs`).
            .max_idle_age(Duration::from_secs(15))
            .build()
            .into();
        Self {
            data_dir,
            router: router.trim_end_matches('/').to_owned(),
            http,
            routed_within: ROUTED_WITHIN,
            under_way: AtomicUsize::new(0),
        }
    }

    /// How many more deliveries there is room for.
    fn room(&self) -> usize {
        MOST_DELIVERING.saturating_sub(self.under_way.load(Ordering::SeqCst))
    }

    /// The production route of `host` in the newest routing table, waited for while there is none, or why there is none.
    /// One that is moving counts: the router holds its requests, or sends them on.
    fn routed(&self, host: &str) -> Result<HostRoute, String> {
        let asked = Instant::now();
        loop {
            let table = crate::last_routes(&self.data_dir).unwrap_or_default();
            let route = table
                .every_route()
                .find(|route| route.host == host && route.environment == RouteEnvironment::Production);
            if let Some(route) = route {
                return Ok(route.clone());
            }
            if asked.elapsed() >= self.routed_within {
                let within = self.routed_within.as_secs();
                return Err(format!("this server's routing table did not route {host} within {within} s"));
            }
            std::thread::sleep(LOOKED_AT_EVERY);
        }
    }

    /// POSTs one delivery through the router: the app's status, or why none came.
    fn deliver(&self, delivery: &AssignedDelivery) -> Result<u16, String> {
        let mut request = self
            .http
            .post(format!("{}{}", self.router, delivery.path))
            .header("host", &delivery.host)
            .header("user-agent", USER_AGENT)
            .header("authorization", format!("Bearer {}", delivery.key))
            .header("x-weft-job-id", &delivery.job)
            .header("x-weft-job-attempt", delivery.attempt.to_string());
        if !delivery.payload.is_empty()
            && serde_json::from_str::<serde_json::Value>(&delivery.payload).is_ok()
        {
            request = request.header("content-type", "application/json");
        }
        // Without it, a project that lets in only the addresses it names would refuse its own jobs.
        match own_key(&self.data_dir) {
            Ok(key) => request = request.header(LOCAL_KEY_HEADER, key),
            Err(error) => {
                tracing::warn!(
                    path = LOCAL_KEY_FILE,
                    %error,
                    "cannot read or make the key of this server's own requests"
                );
            }
        }
        match request.send(delivery.payload.as_bytes()) {
            Ok(response) => Ok(response.status().as_u16()),
            Err(ureq::Error::Timeout(_)) => Err(format!("timed out after {} s", DELIVERY_LIMIT.as_secs())),
            Err(error) => Err(error.to_string()),
        }
    }
}

/// Holds a place among the deliveries under way while it lives.
struct UnderWay(Arc<Deliverer>);

impl UnderWay {
    fn take(deliverer: &Arc<Deliverer>) -> Self {
        deliverer.under_way.fetch_add(1, Ordering::SeqCst);
        Self(Arc::clone(deliverer))
    }
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        self.0.under_way.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Agent {
    /// Claims the due background jobs of the productions placed on this server, as many as there is room for,
    /// held up to `hold` seconds while none is due, and delivers each on a thread of its own. The handles are
    /// returned so a caller can wait for them; the agent's loop lets them run.
    pub fn deliver_jobs(&self, hold: Option<u64>) -> Result<Vec<JoinHandle<()>>, ApiError> {
        let room = self.deliverer.room();
        if room == 0 {
            return Ok(Vec::new());
        }
        let claimed = self.client.claim_deliveries(room, hold)?;
        Ok(claimed
            .deliveries
            .into_iter()
            .map(|delivery| {
                let (place, client, notes, now) = (
                    UnderWay::take(&self.deliverer),
                    self.client.clone(),
                    self.apps.notes(),
                    self.apps.now(),
                );
                std::thread::spawn(move || {
                    let route = place.0.routed(&delivery.host);
                    let started = Instant::now();
                    let answer =
                        route.as_ref().map_err(String::clone).and_then(|_| place.0.deliver(&delivery));
                    let text = said(&delivery, &answer, started);
                    if let Err(error) = client.report_delivery(&delivery.job, delivery.attempt, answer) {
                        tracing::error!(
                            id = %delivery.job,
                            attempt = delivery.attempt,
                            error = %error.message,
                            "could not report a background job's attempt"
                        );
                    }
                    // In the logs of the production build it reached.
                    if let Ok(route) = route {
                        let line = AgentLogLine {
                            project: route.project,
                            revision: route.revision,
                            process: "job".to_owned(),
                            at: now.as_millis(),
                            text,
                        };
                        notes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(line);
                    }
                    drop(place);
                })
            })
            .collect())
    }
}

/// The delivery in a line for the project's logs: `POST /api/email answered 200 in 12 ms (bgj_…, attempt 1 of …)`.
fn said(delivery: &AssignedDelivery, answer: &Result<u16, String>, started: Instant) -> String {
    let what = match answer {
        Ok(status) => format!("answered {status} in {} ms", started.elapsed().as_millis()),
        Err(why) => format!("got no answer: {why}"),
    };
    format!("POST {} {what} (job {}, attempt {})", delivery.path, delivery.job, delivery.attempt)
}

#[cfg(test)]
#[path = "deliveries_tests.rs"]
mod tests;
