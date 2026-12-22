//! A change feed in memory: clones are control planes sharing one store, and every listener on any of them hears
//! each announcement at once.

use std::sync::{Arc, Mutex};

use weft_domain::TeamId;
use weft_ports::{ChangeFeed, ChangeFeedError, Heard, Listening};

use crate::lock;

type Listener = Arc<dyn Fn(Heard) + Send + Sync>;

#[derive(Clone, Default)]
pub struct MemoryChangeFeed(Arc<Mutex<Vec<Listener>>>);

impl std::fmt::Debug for MemoryChangeFeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryChangeFeed").field("listeners", &lock(&self.0).len()).finish()
    }
}

impl ChangeFeed for MemoryChangeFeed {
    async fn announce(&self, team: Option<&TeamId>) -> Result<(), ChangeFeedError> {
        let listeners = lock(&self.0).clone();
        let news = team.map_or(Heard::Everyone, |team| Heard::Team(team.clone()));
        for listener in listeners {
            listener(news.clone());
        }
        Ok(())
    }

    async fn listen(&self, heard: Listener) -> Result<Listening, ChangeFeedError> {
        lock(&self.0).push(heard);
        // Whoever announces tells every listener itself.
        Ok(Box::pin(std::future::pending()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two() -> ((MemoryChangeFeed, MemoryChangeFeed), ()) {
        let one = MemoryChangeFeed::default();
        ((one.clone(), one), ())
    }

    weft_testkit::change_feed_contract!(two());
}
