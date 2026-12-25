//! Lines of Weft's own programs on servers, on their way to the control plane's operator's PostHog project, where the
//! control plane sends its own there (decision 0262). They wait in a buffer beside the control plane's own, so that
//! servers never push out its lines, each server held to a rate (decision 0184); the loop that sends them is
//! `posthog_logs::send_on`, once more. `specs/tla/LogsLeaving.tla` is the model of this buffer too.

use std::sync::LazyLock;

use tracing::Level;
use weft_domain::log_line::{self, LogLine};
use weft_domain::{RateLimit, ServerId, Timestamp};

use crate::api_limits::ApiCounts;
use crate::posthog_logs::{self, Kept, WayIn, Whose};
use crate::state::{AppState, Stores};

/// How many lines a minute are taken from each server: all at once, or 40 each second.
const A_MINUTE: u32 = 2_400;
/// Why a line past that is dropped. It names no server.
static PAST_LIMIT: LazyLock<String> =
    LazyLock::new(|| format!("their servers had sent {A_MINUTE} in a minute already"));

/// The way in for lines from servers. There is one only while the control plane sends its own.
#[derive(Debug)]
pub struct ServerLines {
    from: log_line::Level,
    way_in: WayIn,
    taken: ApiCounts,
}

impl ServerLines {
    /// Takes lines of level `from` and above, and hands back what `posthog_logs::send_on` sends them from.
    pub fn taken_from(from: Level) -> (Self, Kept) {
        let (way_in, kept) = posthog_logs::buffer(Whose::Servers);
        (Self { from: posthog_logs::level(from), way_in, taken: ApiCounts::default() }, kept)
    }

    /// The level from which lines are taken: this one, and those above it.
    pub fn level(&self) -> log_line::Level {
        self.from
    }

    /// Takes `line`, which `server` sent and came at `now`. It never waits: one past the server's rate, or that finds
    /// the buffer full, is dropped and counted. One below the level is left out, and spends nothing of the rate.
    pub fn give(&self, server: &ServerId, line: LogLine, now: Timestamp) {
        if line.level > self.from {
            return;
        }
        // Before the buffer is asked for room, so a server past its rate takes none that is another's.
        if let Ok(limit) = RateLimit::new(A_MINUTE, 60)
            && self.taken.take(server.to_string(), &limit, now).is_err()
        {
            self.way_in.count_dropped(PAST_LIMIT.as_str(), 1);
            return;
        }
        self.way_in.put(line);
    }

    /// Counts `lines` as dropped that no line could be made of. `why` is told on standard error, after "for 3 of them".
    pub fn count_dropped(&self, why: &'static str, lines: u64) {
        self.way_in.count_dropped(why, lines);
    }
}

/// What goes to PostHog, each in a loop of the name beside it: the control plane's own lines, where they are kept from
/// some level on, and with them those of servers, which the state takes from here on. Otherwise nothing, and no way in.
/// Both name a team as the state's events do.
pub fn beside<S: Stores>(
    state: AppState<S>,
    own: Option<(Level, Kept)>,
) -> (AppState<S>, Vec<(&'static str, Kept)>) {
    let Some((level, own)) = own else { return (state, Vec::new()) };
    let (lines, servers) = ServerLines::taken_from(level);
    let kept = [("PostHog logs", own), ("PostHog logs of servers", servers)];
    let key = &state.database.analytics_key;
    let kept = kept.map(|(name, kept)| (name, kept.naming_teams_by(key.clone()))).into();
    (state.with_server_lines(lines), kept)
}

#[cfg(test)]
#[path = "server_lines_tests.rs"]
mod tests;
