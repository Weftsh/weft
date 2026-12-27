//! Time that is somebody else's: how long a loop waits in all for one bucket or endpoint. Between two things it asks of
//! them the loop asks the database, and waits for one of the places the loops share; none of that is theirs, and with it
//! counted a slow database is called a slow bucket, pass after pass (decision 1288). ast-grep's `clock-begun-by-hand` and
//! `limit-around-the-database` keep other clocks out of these loops.

use std::fmt;
use std::future::Future;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::{Instant, timeout};

/// So much time, spent on one piece of work after another, and only while one runs.
#[derive(Debug)]
pub(crate) struct OutsideTime {
    limit: Duration,
    /// Held while a piece of work runs, so no two spend it at once.
    left: Mutex<Duration>,
}

impl OutsideTime {
    pub(crate) fn of(limit: Duration) -> Self {
        Self { limit, left: Mutex::new(limit) }
    }

    /// What `work` comes to, which waits for them and for nothing of ours, unless the time is used up before it ends.
    /// Once it is, no work is begun any more.
    pub(crate) async fn spend<T>(&self, work: impl Future<Output = T>) -> Result<T, TookLonger> {
        let mut left = self.left.lock().await;
        if left.is_zero() {
            return Err(TookLonger(self.limit));
        }
        let asked = Instant::now();
        let came_to = timeout(*left, work).await;
        *left = left.saturating_sub(asked.elapsed());
        came_to.map_err(|_| TookLonger(self.limit))
    }
}

/// They had the whole limit and were not done. Reads on after their name: "its bucket took longer than 20 s".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TookLonger(Duration);

impl fmt::Display for TookLonger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "took longer than {} s", self.0.as_secs())
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::sleep;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(20);

    /// Work that takes so many seconds from when it begins.
    async fn takes(seconds: u64) {
        sleep(Duration::from_secs(seconds)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn only_the_work_it_is_handed_counts_and_none_is_begun_once_it_is_used_up() {
        let time = OutsideTime::of(LIMIT);
        assert_eq!(time.spend(takes(9)).await, Ok(()));
        takes(100).await;
        assert_eq!(time.spend(takes(9)).await, Ok(()));
        takes(100).await;
        let began = Instant::now();
        let late = time.spend(takes(3)).await.unwrap_err();
        assert_eq!(late.to_string(), "took longer than 20 s");
        assert_eq!(began.elapsed().as_secs(), 2, "what the two before it left");
        let mut asked = false;
        assert_eq!(time.spend(async { asked = true }).await, Err(late));
        assert!(!asked);
    }

    #[tokio::test(start_paused = true)]
    async fn two_pieces_at_once_go_one_after_the_other() {
        let (time, began) = (OutsideTime::of(LIMIT), Instant::now());
        let both = tokio::join!(time.spend(takes(8)), time.spend(takes(8)));
        assert_eq!((both, began.elapsed().as_secs()), ((Ok(()), Ok(())), 16));
        assert!(time.spend(takes(5)).await.is_err());
        assert_eq!(began.elapsed().as_secs(), 20);
    }
}
