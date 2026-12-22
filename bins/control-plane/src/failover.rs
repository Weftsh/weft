//! The failover loop (decision 0177, `specs/tla/ServerFailover.tla`): every ten seconds, on every control plane that
//! runs, with no lock between them, since each app's move is a compare-and-set in the store. A server whose agent
//! has been quiet half a minute and whose router does not answer from outside has its apps started on its team's
//! other servers (by the use case, which writes each to the team's activity log, and tells the team the server went
//! offline when no look has); here, the team's held claims and DNS are woken at once, and each app started again, and
//! each server told offline, is sent as an analytics event.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::time::Duration;

use weft_adapter_fetch::HttpProbe;
use weft_application::{FailedOver, FailingOver};
use weft_domain::Timestamp;
use weft_ports::{Clock, UptimeProbe};

use crate::offline::SERVER_OFFLINE;
use crate::state::{AppState, Stores};

/// How often failed servers are looked for: with half a minute to judge and a minute of resolvers, a failed server's
/// visitors reach its apps elsewhere within about a minute and a half.
pub const EVERY: Duration = Duration::from_secs(10);

/// The analytics event of an app started again on another server.
pub const APP_FAILED_OVER: &str = "app_failed_over";

/// The failover use case over this control plane's stores.
pub type FailingOverOf<'a, S, U> = FailingOver<
    'a,
    <S as Stores>::Servers,
    <S as Stores>::Projects,
    <S as Stores>::Activity,
    <S as Stores>::Domains,
    U,
    dyn Clock,
    <S as Stores>::Rollouts,
>;

impl<S: Stores> AppState<S> {
    /// Failing over, asking routers through `probe`, for a control plane that started at `started`.
    pub fn failing_over<'a, U: UptimeProbe>(
        &'a self,
        probe: &'a U,
        started: Timestamp,
    ) -> FailingOverOf<'a, S, U> {
        FailingOver {
            servers: &*self.servers,
            projects: &*self.projects,
            activity: &*self.activity,
            domains: &*self.custom_domains,
            published: self.names_published.load(Ordering::Relaxed),
            probe,
            clock: &*self.clock,
            started,
            rollouts: &*self.rollouts,
        }
    }
}

/// One pass: each failed server and what became of its apps, each announced as it is seen to and not at the pass's end.
/// The apps left for want of a server are kept for the autoscaler, which counts them as waiting for one.
pub async fn fail_over_every_failed_server<S: Stores, U: UptimeProbe>(
    state: &AppState<S>,
    probe: &U,
    started: Timestamp,
) -> Result<Vec<FailedOver>, String> {
    let failing_over = state.failing_over(probe, started);
    let passed = failing_over.pass(|failed| async move {
        announce(state, &failed).await;
        failed
    });
    let passed = passed.await.map_err(|e| e.to_string())?;
    state.stranded.keep(&passed);
    let told: Vec<_> = passed.iter().filter(|f| f.told.is_some()).map(|f| f.server.clone()).collect();
    if !told.is_empty() {
        crate::hooks::servers_offline(state, &told).await;
    }
    Ok(passed)
}

/// A team that had an app started elsewhere, or a spread dropped, has its held claims and DNS woken at once, and each app
/// is sent as an analytics event, as is a server it told offline (the offline loop's event).
async fn announce<S: Stores>(state: &AppState<S>, failed: &FailedOver) {
    if failed.moved.is_empty() && failed.dropped.is_empty() {
        return;
    }
    state.changes.announce(Some(&failed.team)).await;
    for (app, to) in &failed.moved {
        let properties = BTreeMap::from([
            ("server".to_owned(), failed.server.to_string()),
            ("to".to_owned(), to.to_string()),
            ("environment".to_owned(), app.environment.to_string()),
        ]);
        state.capture(&failed.team, APP_FAILED_OVER, properties);
    }
    if failed.told.is_some() {
        let properties = BTreeMap::from([("server".to_owned(), failed.server.to_string())]);
        state.capture(&failed.team, SERVER_OFFLINE, properties);
    }
}

/// Looks for failed servers every `EVERY` until the process stops, asking routers through `probe` at their own
/// addresses, and saying in its log what it moved.
pub async fn run<S: Stores>(state: AppState<S>, probe: HttpProbe) {
    let started = state.clock.now();
    loop {
        tokio::time::sleep(EVERY).await;
        match fail_over_every_failed_server(&state, &probe, started).await {
            Ok(passed) => {
                for failed in passed {
                    for (app, to) in failed.moved {
                        eprintln!(
                            "failover: {}: {} failed: {}'s {} started again on {to}",
                            failed.team, failed.server, app.project, app.environment
                        );
                    }
                    if let Some(why) = failed.unfinished {
                        eprintln!(
                            "failover: {}: {}: left to the next pass: {why}",
                            failed.team, failed.server
                        );
                    }
                    if let Some(entry) = failed.told {
                        eprintln!("servers: {}: {}: {}", entry.team, entry.what, entry.why);
                    }
                }
            }
            Err(error) => eprintln!("failover: {error}"),
        }
    }
}
