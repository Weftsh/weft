//! Stopping well. systemd stops the router with SIGTERM, as every restart does (an install, a reboot), and a router
//! stops the same way once the next release's router serves in its place (decision 0115): it stops taking
//! connections, gives the requests in flight a few seconds to finish, then writes a last load report and keeps every
//! minute it counted, the one in progress too, so the router after it carries on from them (decisions 0054 and 0099),
//! and who it let in and refused in that minute, so the project's access log loses none of it (decision 0059).

use std::time::Duration;

use tokio::sync::watch;

use crate::state::{RouterState, all_written};

/// How long the requests in flight have to finish once the router is asked to stop: no new connection is taken
/// meanwhile, so it is short, and a stream still open after it is cut.
pub const DRAIN: Duration = Duration::from_secs(5);

/// What each listener watches for the router being asked to stop.
#[derive(Debug, Clone)]
pub struct Stop(watch::Receiver<bool>);

/// Asks every listener watching its `Stop` to stop; dropped without asking, they never do.
#[derive(Debug)]
pub struct Stopper(watch::Sender<bool>);

impl Stop {
    /// A stopper and what it stops.
    pub fn new() -> (Stopper, Self) {
        let (asking, watching) = watch::channel(false);
        (Stopper(asking), Self(watching))
    }

    /// A stop never asked for.
    pub fn never() -> Self {
        Self::new().1
    }

    /// Waits until the router is asked to stop.
    pub async fn asked(&mut self) {
        if self.0.wait_for(|asked| *asked).await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

impl Stopper {
    /// Asks every listener to stop: each takes no new connection, and closes each of its own once its request
    /// is answered.
    pub fn stop(&self) {
        self.0.send_replace(true);
    }
}

impl RouterState {
    /// Once its listeners have stopped: a last load report for the agent, and every minute it counted kept on the
    /// server, the one in progress too, as are who it let in and refused in that minute, for the agent to send. The
    /// next router reads the counts, and adds what it counts and logs to them.
    pub fn stopped(&self, at_ms: u64) -> std::io::Result<()> {
        // Each is written whatever became of the others: nothing here has another turn.
        let report = self.report_load(at_ms);
        let now = self.clock.now().as_millis();
        let access = self.access.write_every(self.data_dir(), now);
        let minutes = self.meter.keep_all(self.data_dir(), now);
        all_written([
            ("the last load report", report),
            ("the access log", access),
            ("the minutes it counted", minutes),
        ])
    }

    /// Carries the counts on from the last load report on the server, in place of the one read as it started: for a
    /// router that took over from another while it still served, once that one has written its last (decision 0115).
    pub fn carry_on(&self) {
        self.meter.carry_on(crate::load::last_minutes(self.data_dir()));
    }
}

#[cfg(test)]
#[path = "stopping_tests.rs"]
mod tests;
