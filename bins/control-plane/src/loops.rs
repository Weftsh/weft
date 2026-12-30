//! The control plane's loops beside its API: the autoscaler, the moves, each server's standing, alerts, webhooks, uptime and
//! the rest. Each runs for the life of the process, so one that ends has failed, by a panic most likely, and the
//! control plane then stops, for what runs it (systemd, a container's restart policy) to start it again. Before, each
//! was a `tokio::spawn` nobody held: one that panicked ended alone, and the API served on with, say, no server ever
//! looked at again. An agent whose disk filled showed it (its `eprintln!` panics then): its own loops are threads,
//! held the same way (`weft-agent`'s `held.rs`).

use std::any::Any;
use std::collections::HashMap;
use std::future::Future;

use tokio::sync::watch;
use tokio::task::{AbortHandle, Id, JoinError, JoinSet};
use tracing::Instrument;
use weft_adapter_fetch::HttpProbe;
use weft_application::key_ring::KeyPhase;

use crate::{AppState, Stores};

/// Turns true once the control plane stops, for a loop that then finishes what it has under way.
pub type Stopping = watch::Receiver<bool>;

/// The loops the control plane started, each by its name.
#[derive(Debug, Default)]
pub struct Loops {
    running: JoinSet<()>,
    names: HashMap<Id, &'static str>,
    /// Those that stop where they stand.
    dropped: Vec<AbortHandle>,
    stopping: watch::Sender<bool>,
}

impl Loops {
    /// Every loop the control plane runs beside its API, as its settings call for, started; each server's
    /// production checked from outside through `probe`, and each quiet server's router asked through it too. DNS's
    /// loop is started where its publisher is chosen.
    pub fn of<S: Stores>(state: &AppState<S>, probe: HttpProbe) -> Self {
        let mut loops = Self::default();
        if let Some(hearing) = state.changes.hearing() {
            loops.start("other control planes' changes", hearing);
        }
        loops.start("autoscaler", crate::autoscaler::run(state.clone()));
        if state.plan().is_some() {
            loops.start("billing", crate::billing::run(state.clone()));
            loops.start("Stripe's events", crate::stripe_events::run(state.clone()));
            loops.start("Stripe's endpoint", crate::stripe_endpoint::run(state.clone()));
            loops.start("referrals", crate::referral_pass::run(state.clone()));
        }
        loops.start("edge", crate::edge::run(state.clone(), probe.direct()));
        loops.start("background jobs' upkeep", crate::job_upkeep::run(state.clone()));
        loops.start("uploads' sweep", crate::upload_sweep::run(state.clone()));
        loops.start("gone previews' builds", crate::gone_builds::run(state.clone()));
        loops.start("deleted projects' sweep", crate::left_behind::run(state.clone()));
        loops.start_finishing("SSH keys given up", |stopping| {
            crate::ssh_keys_given_up::run(state.clone(), stopping)
        });
        loops.start("services' backups", crate::service_backups::run(state.clone()));
        loops.start("deleted branches' previews", crate::deleted_branches::run(state.clone()));
        loops.start("moves", crate::moving::run(state.clone()));
        loops.start("servers' standing", crate::offline::run(state.clone(), probe.direct()));
        if state.mails() {
            loops.start("alerts", crate::alerts::run(state.clone()));
        }
        if state.weft_app.is_some() {
            loops.start("GitHub App's events", crate::github_events::run(state.clone()));
        }
        if state.analytics.is_some() {
            loops.start("active teams", crate::team_active::run(state.clone()));
        }
        loops.start("webhooks", crate::hooks::run(state.clone()));
        loops.start("failover", crate::failover::run(state.clone(), probe.direct()));
        loops.start("uptime", crate::uptime::run(state.clone(), probe));
        if state.reputation.is_some() {
            loops.start("reputation", crate::reputation::run(state.clone()));
        }
        let switched = state.secret_keys.as_ref().filter(|keys| keys.phase() == KeyPhase::Switched);
        if let Some(keys) = switched {
            loops
                .start("secret key's pass", crate::rekeying::run(state.clone(), std::sync::Arc::clone(keys)));
        }
        loops
    }

    /// What each loop started is called.
    #[cfg(test)]
    pub(crate) fn names(&self) -> std::collections::BTreeSet<&'static str> {
        self.names.values().copied().collect()
    }

    /// Starts `work` on the runtime as the loop called `name`.
    pub fn start(&mut self, name: &'static str, work: impl Future<Output = ()> + Send + 'static) {
        let started = self.running.spawn(work);
        self.names.insert(started.id(), name);
        self.dropped.push(started);
    }

    /// Starts a loop that must not be stopped halfway: it is told when the control plane stops, and `finish` waits for
    /// it. The control plane is started again only after that, so it has to end within seconds, whoever it waits on.
    pub fn start_finishing<F>(&mut self, name: &'static str, work: impl FnOnce(Stopping) -> F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let started = self.running.spawn(work(self.stopping.subscribe()));
        self.names.insert(started.id(), name);
    }

    /// Stops every loop: those started with `start_finishing` once they have finished, the others where they stand.
    pub async fn finish(mut self) {
        self.stopping.send_replace(true);
        for one in &self.dropped {
            one.abort();
        }
        while self.running.join_next().await.is_some() {}
    }

    /// Waits for the first loop to end, and says which and how; while none was started, waits for ever.
    pub async fn first_ended(&mut self) -> String {
        let Some(ended) = self.running.join_next_with_id().await else {
            return std::future::pending().await;
        };
        let (id, how) = match ended {
            Ok((id, ())) => (id, "ended".to_owned()),
            Err(error) => (error.id(), failed(error)),
        };
        let name = self.names.get(&id).copied().unwrap_or("unnamed");
        format!("the {name} loop {how}")
    }
}

/// Runs `work` on the side of the request that asked for it: something that ends by itself in moments (an event sent, a
/// comment written), which nobody waits for and whose failure is its own. Its lines are still the request's, with its
/// id. What is meant to last is one of the `Loops`: this is the one place the control plane starts a task nobody holds
/// (`.unslop/ast-grep/rules/task-nobody-holds.yml`).
pub(crate) fn aside(work: impl Future<Output = ()> + Send + 'static) {
    // Held by nobody, as said above.
    // ast-grep-ignore: task-nobody-holds
    tokio::spawn(work.in_current_span());
}

fn failed(error: JoinError) -> String {
    match error.try_into_panic() {
        Ok(panic) => format!("panicked: {}", said(panic.as_ref())),
        Err(_) => "was cancelled".to_owned(),
    }
}

/// What a panic said, when it said it in words.
fn said(panic: &(dyn Any + Send)) -> String {
    let words = panic.downcast_ref::<&str>().map(|said| (*said).to_owned());
    words.or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_else(|| "(no message)".to_owned())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
    use weft_adapter_fetch::HttpProbe;
    use weft_domain::TeamId;
    use weft_ports::{ChangeFeed, ChangeFeedError, Heard, Listening};
    use weft_testkit::time_that_ran::Limit;

    use super::Loops;
    use crate::changes::Changes;

    async fn steady() {
        std::future::pending::<()>().await;
    }

    #[tokio::test]
    async fn a_loop_that_panics_ends_the_wait_and_is_named() {
        let mut loops = Loops::default();
        loops.start("autoscaler", steady());
        // What `eprintln!` does once the disk its output goes to is full.
        loops.start("offline", async {
            panic!("failed printing to stderr: No space left on device (os error 28)")
        });
        loops.start("moves", steady());
        let ended = Limit::of(Duration::from_secs(10)).wait_for(loops.first_ended()).await;
        assert_eq!(
            ended.as_deref(),
            Ok("the offline loop panicked: failed printing to stderr: No space left on device (os error 28)")
        );
    }

    #[tokio::test]
    async fn a_loop_that_returns_ends_the_wait_too() {
        let mut loops = Loops::default();
        loops.start("uptime", steady());
        loops.start("edge", async {});
        let ended = Limit::of(Duration::from_secs(10)).wait_for(loops.first_ended()).await;
        assert_eq!(ended.as_deref(), Ok("the edge loop ended"));
    }

    /// The listener was a task its adapter started and nobody held: it ended, and claims held here heard of nothing
    /// made on another control plane.
    #[tokio::test]
    async fn the_change_feeds_listener_is_handed_over_once_and_its_end_is_seen() {
        /// A feed whose listener fails, as one does on a full disk when it says that Postgres went away.
        struct Failing;
        impl ChangeFeed for Failing {
            async fn announce(&self, _: Option<&TeamId>) -> Result<(), ChangeFeedError> {
                Ok(())
            }
            async fn listen(
                &self,
                _: Arc<dyn Fn(Heard) + Send + Sync>,
            ) -> Result<Listening, ChangeFeedError> {
                Ok(Box::pin(async { panic!("failed printing to stderr") }))
            }
        }
        let changes = Changes::shared(Failing).await.unwrap();
        let mut loops = Loops::default();
        loops
            .start("other control planes' changes", changes.hearing().expect("a shared feed has a listener"));
        assert!(changes.hearing().is_none(), "one loop runs it");
        let ended = Limit::of(Duration::from_secs(10)).wait_for(loops.first_ended()).await;
        assert_eq!(
            ended.as_deref(),
            Ok("the other control planes' changes loop panicked: failed printing to stderr")
        );
    }

    #[tokio::test]
    async fn only_a_control_plane_that_bills_asks_who_of_the_referred_has_paid() {
        let bills = crate::http::tests::state().with_stripe(
            Arc::new(FakeStripe::default()),
            "whsec_a_made_up_secret_for_tests_0",
            PLAN_PRICE,
        );
        for (state, asks) in [(crate::http::tests::state(), false), (bills, true)] {
            let loops = Loops::of(&state, HttpProbe::new().unwrap());
            assert_eq!(loops.names.values().any(|name| *name == "referrals"), asks);
        }
    }

    /// A control plane that stops waits for the loop that finishes its work, and for no other.
    #[tokio::test]
    async fn stopping_lets_a_loop_finish_what_it_has_under_way_and_drops_the_others() {
        let (done, was_done) = tokio::sync::oneshot::channel();
        let mut loops = Loops::default();
        loops.start("autoscaler", steady());
        loops.start_finishing("SSH keys given up", |mut stopping| async move {
            stopping.wait_for(|stopping| *stopping).await.expect("told while the loops are held");
            tokio::time::sleep(Duration::from_millis(50)).await;
            done.send(()).unwrap();
        });
        assert!(Limit::of(Duration::from_secs(10)).wait_for(loops.finish()).await.is_ok());
        assert_eq!(was_done.await, Ok(()));
    }

    #[tokio::test]
    async fn while_every_loop_runs_the_wait_goes_on() {
        let mut loops = Loops::default();
        loops.start("autoscaler", steady());
        loops.start("offline", steady());
        let ended = tokio::time::timeout(Duration::from_millis(100), loops.first_ended()).await;
        assert!(ended.is_err(), "{ended:?}");
        let mut none = Loops::default();
        assert!(tokio::time::timeout(Duration::from_millis(50), none.first_ended()).await.is_err());
    }
}
