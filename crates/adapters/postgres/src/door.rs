//! The line of what has had no place in a share yet (`places.rs`): one of it at a time waits for a place, and the others
//! for their turn at that. They have it in the order they came, but for one whose news came while it waited: that goes
//! past the others, and after one that did the first of all goes, news or none. So a team that changes all day keeps
//! nobody waiting for good (decision 1532, `specs/tla/ClaimPlaces.tla`).

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::oneshot;

/// Says whether something changed since for whoever waits.
pub(crate) type News = Box<dyn Fn() -> bool + Send + Sync>;

/// Clones are the same door.
#[derive(Clone, Default)]
pub(crate) struct Door(Arc<Mutex<Line>>);

#[derive(Default)]
struct Line {
    waiting: VecDeque<Waits>,
    /// Whether somebody has the turn.
    taken: bool,
    /// Whether the last who was given it went past one that came before.
    passed: bool,
    closed: bool,
}

struct Waits {
    news: Option<News>,
    turn: oneshot::Sender<Turn>,
}

/// The turn at waiting for a place, the next one's as this is dropped.
pub(crate) struct Turn(Door);

impl Drop for Turn {
    fn drop(&mut self) {
        let next = self.0.line().next();
        if let Some(next) = next {
            // Given up at this very moment, it comes back here and goes to the one after.
            let _ = next.turn.send(Self(self.0.clone()));
        }
    }
}

impl Line {
    /// Who has the turn next, or none, and then it is free.
    fn next(&mut self) -> Option<Waits> {
        // An agent that hung up waits no longer.
        self.waiting.retain(|one| !one.turn.is_closed());
        let has_news = |one: &Waits| one.news.as_ref().is_some_and(|news| news());
        let first = if self.passed { None } else { self.waiting.iter().position(has_news) };
        let at = first.unwrap_or(0);
        self.passed = at > 0;
        let next = self.waiting.remove(at);
        self.taken = next.is_some();
        next
    }
}

impl Door {
    fn line(&self) -> MutexGuard<'_, Line> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The turn, once it is this one's, or none where the door is closed.
    pub(crate) async fn turn(&self, news: Option<News>) -> Option<Turn> {
        let mine = {
            let mut line = self.line();
            if line.closed {
                return None;
            }
            if !line.taken {
                line.taken = true;
                return Some(Turn(self.clone()));
            }
            let (turn, mine) = oneshot::channel();
            line.waiting.push_back(Waits { news, turn });
            mine
        };
        mine.await.ok()
    }

    /// Lets all who wait at it go on, and whoever comes.
    pub(crate) fn close(&self) {
        let waited = {
            let mut line = self.line();
            line.closed = true;
            std::mem::take(&mut line.waiting)
        };
        drop(waited);
    }
}

impl fmt::Debug for Door {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Door").field("waiting", &self.line().waiting.len()).finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "door_tests.rs"]
mod tests;
