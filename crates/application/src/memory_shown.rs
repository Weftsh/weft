//! What a project's page says of an app's memory beside the setting: what is set aside for it now, what its next deploy
//! gets, and that its server's agent is from before an app could have its own (decision 0257, choice 7).

use weft_domain::ServerId;

use crate::placing::{App, AtWork, WhereTo, booked_away};

/// An app's memory as it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryNow {
    /// The megabytes set aside for it; `None` while it is placed nowhere.
    pub aside_mb: Option<u64>,
    /// The megabytes its next deploy gets.
    pub next_mb: u64,
    /// The server of that deploy, where its agent holds the app to another amount than its project says.
    pub older_agent: Option<ServerId>,
}

impl WhereTo {
    /// The memory of `app`, one of the team's. Its next deploy goes to the server it is moving to, else to the one it is
    /// on, else to the one placement would choose now; while there is none, it is taken to be one that takes figures.
    pub fn memory_of(&self, app: &App) -> MemoryNow {
        let need = self.figures.need(app);
        let placed = self.placed(app);
        let goes_to = placed
            .map(|placed| {
                booked_away(placed, &self.moving).map_or(&placed.server, |moving| &moving.to).clone()
            })
            .or_else(|| self.server_for(app, &AtWork::default()).ok());
        let record = goes_to.and_then(|server| self.records.iter().find(|record| record.id == server));
        let next_mb = need.memory_by_agent(record.is_none_or(|record| record.takes_memory));
        MemoryNow {
            aside_mb: placed.map(|placed| placed.memory_mb),
            next_mb,
            older_agent: record.filter(|_| next_mb != need.memory_mb).map(|record| record.id.clone()),
        }
    }
}

#[cfg(test)]
#[path = "memory_shown_tests.rs"]
mod tests;
