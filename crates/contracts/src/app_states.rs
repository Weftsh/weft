//! What servers say of the apps they serve, on the wire (decision 0097): the router's word to the agent beside it, the
//! agent's to the control plane, and what each deployment and server shows of it.

use serde::{Deserialize, Serialize};
use weft_domain::{ServerApp, ServerId, StateCounts, Timestamp};

/// Where agents send what their server serves.
pub const APPS_ROUTE: (crate::operations::Method, &str) = (crate::operations::Method::Post, "/v1/agent/apps");

/// One app as the router saw it, in its load report (`apps` in `<data>/load.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SeenApp {
    /// `open`, `frozen`, `waking`, or `starting` while the router has not heard from the agent since it started.
    pub mode: String,
    /// When someone last opened it, or when the router first saw it if nobody has since, in milliseconds since the
    /// Unix epoch.
    pub last_visit: u64,
}

/// One app a server serves, as its agent says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReportedApp {
    pub project: String,
    pub revision: String,
    /// `running`, `idle`, `frozen` or `waking`, when the agent said it.
    pub state: String,
    /// When someone last opened it, as its router says; absent when its router has not seen it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_visit: Option<u64>,
    /// How long it may go unvisited before it freezes; absent when it never freezes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze_after_seconds: Option<u64>,
}

/// The body of `POST /v1/agent/apps`: everything the server serves now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AppsReport {
    pub server: String,
    pub apps: Vec<ReportedApp>,
}

/// What a deployment's app is doing, as the server serving it last said (decision 0097).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AppView {
    /// `running`, `idle` (nobody has opened it for a minute, and it freezes when its time is up), `frozen` (the next
    /// visit wakes it) or `waking`.
    pub state: String,
    /// The server that says so.
    pub server: String,
    /// When someone last opened it, for an app that may freeze, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_visit: Option<u64>,
    /// How long it may go unvisited before it freezes; absent when it never freezes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze_after_seconds: Option<u64>,
    /// For an idle app, how long until it freezes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freezes_in_seconds: Option<u64>,
}

impl AppView {
    /// `app` at `now`, as `server` said it.
    pub fn of(server: &ServerId, app: &ServerApp, now: Timestamp) -> Self {
        let may_freeze = app.freeze_after.is_some();
        Self {
            state: app.state(now).word().to_owned(),
            server: server.to_string(),
            last_visit: app.last_visit.filter(|_| may_freeze).map(Timestamp::as_millis),
            freeze_after_seconds: app.freeze_after.map(|after| after.as_secs()),
            freezes_in_seconds: app.freezes_in(now).map(|left| left.as_secs()),
        }
    }
}

fn zero(count: &u32) -> bool {
    *count == 0
}

/// How many of a server's apps run, idle, sleep or wake, as it last said (decision 0097); a state none is in is left
/// out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StatesView {
    #[serde(default, skip_serializing_if = "zero")]
    pub running: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub idle: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub frozen: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub waking: u32,
}

impl From<StateCounts> for StatesView {
    fn from(counts: StateCounts) -> Self {
        Self { running: counts.running, idle: counts.idle, frozen: counts.frozen, waking: counts.waking }
    }
}

impl StatesView {
    /// `1 running, 2 frozen`; empty when it serves nothing.
    pub fn said(&self) -> String {
        [(self.running, "running"), (self.idle, "idle"), (self.frozen, "frozen"), (self.waking, "waking")]
            .into_iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, state)| format!("{count} {state}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// How many more apps a server's free memory holds, by what placement sets aside for each, of the kinds its labels let
/// it take (decision 0097).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RoomView {
    pub productions: u64,
    /// A project's previews, all its branches together.
    pub previews: u64,
}

impl From<weft_domain::Room> for RoomView {
    fn from(room: weft_domain::Room) -> Self {
        Self { productions: room.productions, previews: room.previews }
    }
}

impl RoomView {
    /// `room for 3 more productions or 7 more projects' previews`, or that only previews fit, or that new apps wait for
    /// another server.
    pub fn said(&self) -> String {
        let productions = match self.productions {
            1 => "1 more production".to_owned(),
            n => format!("{n} more productions"),
        };
        let previews = match self.previews {
            1 => "1 more project's previews".to_owned(),
            n => format!("{n} more projects' previews"),
        };
        match (self.productions, self.previews) {
            (0, 0) => "full: new apps wait for another server".to_owned(),
            (0, _) => format!("room for {previews}, and no production"),
            (_, 0) => format!("room for {productions}"),
            _ => format!("room for {productions} or {previews}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_many_more_fit_or_that_none_do() {
        let said = |productions, previews| RoomView { productions, previews }.said();
        assert_eq!(said(3, 7), "room for 3 more productions or 7 more projects' previews");
        assert_eq!(said(1, 3), "room for 1 more production or 3 more projects' previews");
        assert_eq!(said(0, 1), "room for 1 more project's previews, and no production");
        assert_eq!(said(2, 0), "room for 2 more productions", "a server that takes no previews");
        assert_eq!(said(0, 0), "full: new apps wait for another server");
    }

    #[test]
    fn says_only_the_states_its_apps_are_in() {
        let states = StatesView { running: 1, frozen: 2, ..StatesView::default() };
        assert_eq!(states.said(), "1 running, 2 frozen");
        assert_eq!(StatesView::default().said(), "");
        let json = serde_json::to_value(&states).unwrap();
        assert_eq!(json, serde_json::json!({"running": 1, "frozen": 2}));
    }
}
