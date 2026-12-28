//! What a project's page says of an app's memory beside the setting: what is set aside for it now, what its next deploy
//! gets, and which server's agent is from before an app could have its own (decision 0257, choice 7): its home's, or that
//! of a spread, which goes on serving with what such an agent holds it to (decision 1028, choice 4).

use weft_domain::{EnvTarget, ServerId, Spread, SpreadPhase};

use crate::placing::{App, AtWork, WhereTo, booked_away};

/// An app's memory as it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryNow {
    /// The megabytes set aside for it; `None` while it is placed nowhere.
    pub aside_mb: Option<u64>,
    /// The megabytes its next deploy gets.
    pub next_mb: u64,
    /// The server whose agent, from before memory settings, holds the app to another amount than its project says.
    pub older_agent: Option<OlderAgent>,
}

/// A server whose agent is from before an app could have its own amount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OlderAgent {
    pub server: ServerId,
    /// What a spread of the app has set aside there; `None` where the server is that of the app's next deploy.
    pub spread_mb: Option<u64>,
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
            older_agent: record
                .filter(|_| next_mb != need.memory_mb)
                .map(|record| OlderAgent { server: record.id.clone(), spread_mb: None })
                .or_else(|| self.spread_with_more(app, need.memory_mb)),
        }
    }

    /// Where a spread of `app` on an older agent has more than `says_mb`, what its project says, and keeps it: the first by
    /// server id. One that has less ends with the next deploy (decision 1028, choice 1), and one that leaves is ending.
    fn spread_with_more(&self, app: &App, says_mb: u64) -> Option<OlderAgent> {
        let older = |server: &ServerId| self.records.iter().any(|r| &r.id == server && !r.takes_memory);
        let keeps_more = |spread: &&Spread| {
            (&spread.project, EnvTarget::Production) == (&app.0, app.1)
                && matches!(spread.phase, SpreadPhase::Starting | SpreadPhase::Serving)
                && spread.memory_mb > says_mb
                && older(&spread.server)
        };
        let spread = self.spreads.iter().filter(keeps_more).min_by_key(|spread| &spread.server)?;
        Some(OlderAgent { server: spread.server.clone(), spread_mb: Some(spread.memory_mb) })
    }
}

#[cfg(test)]
#[path = "memory_shown_tests.rs"]
mod tests;
