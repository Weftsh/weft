//! What the router does beside answering: freezing idle apps, telling the agent how busy each app was, asking for
//! certificates, and holding each app's ports for its calls inside the team's networks and for its services. Each runs
//! for the life of the router, so one that ends has failed, by a panic most likely, and the router then stops,
//! gracefully, for systemd to start it again. Before, each was a `tokio::spawn` nobody held: one that panicked ended
//! alone, and the router served on with, say, no certificate ever renewed or no app ever frozen again. A full disk
//! showed it: `eprintln!` panics then, and the load report printed when it could not write (`lines.rs` drops such a
//! line now). The agent's loops (`held.rs`) and the control plane's (`loops.rs`) are held the same way.

use std::any::Any;
use std::collections::HashMap;
use std::future::Future;

use tokio::task::{Id, JoinError, JoinSet};

/// The duties the router started, each by its name.
#[derive(Debug, Default)]
pub struct Duties {
    running: JoinSet<()>,
    names: HashMap<Id, &'static str>,
}

impl Duties {
    /// Starts `work` on the runtime as the duty called `name`.
    pub fn start(&mut self, name: &'static str, work: impl Future<Output = ()> + Send + 'static) {
        let started = self.running.spawn(work);
        self.names.insert(started.id(), name);
    }

    /// Waits for the first duty to end, and says which and how; while none was started, waits for ever.
    pub async fn first_ended(&mut self) -> String {
        let Some(ended) = self.running.join_next_with_id().await else {
            return std::future::pending().await;
        };
        let (id, how) = match ended {
            Ok((id, ())) => (id, "ended".to_owned()),
            Err(error) => (error.id(), failed(error)),
        };
        let name = self.names.get(&id).copied().unwrap_or("unnamed");
        format!("its {name} duty {how}")
    }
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
    use std::time::Duration;

    use super::Duties;
    use weft_testkit::time_that_ran::Limit;

    async fn steady() {
        std::future::pending::<()>().await;
    }

    #[tokio::test]
    async fn a_duty_that_panics_ends_the_wait_and_is_named() {
        let mut duties = Duties::default();
        duties.start("freeze sweep", steady());
        // What `eprintln!` did once the disk its output went to was full.
        duties.start("load report", async {
            panic!("failed printing to stderr: No space left on device (os error 28)")
        });
        duties.start("certificates", steady());
        let ended = Limit::of(Duration::from_secs(10)).wait_for(duties.first_ended()).await;
        assert_eq!(
            ended.as_deref(),
            Ok(
                "its load report duty panicked: failed printing to stderr: No space left on device (os error 28)"
            )
        );
    }

    #[tokio::test]
    async fn a_duty_that_returns_ends_the_wait_too() {
        let mut duties = Duties::default();
        duties.start("freeze sweep", steady());
        duties.start("callers", async {});
        let ended = Limit::of(Duration::from_secs(10)).wait_for(duties.first_ended()).await;
        assert_eq!(ended.as_deref(), Ok("its callers duty ended"));
    }

    #[tokio::test]
    async fn while_every_duty_runs_the_wait_goes_on() {
        let mut duties = Duties::default();
        duties.start("freeze sweep", steady());
        duties.start("load report", steady());
        let ended = tokio::time::timeout(Duration::from_millis(100), duties.first_ended()).await;
        assert!(ended.is_err(), "{ended:?}");
        let mut none = Duties::default();
        assert!(tokio::time::timeout(Duration::from_millis(50), none.first_ended()).await.is_err());
    }
}
