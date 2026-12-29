//! What servers say of the apps they serve, on the wire (decision 0097): the router's word to the agent beside it, the
//! agent's to the control plane, and what each deployment and server shows of it.

use serde::{Deserialize, Serialize};
use weft_domain::{
    OneLine, OverMemory, PREVIEW_MEMORY_MB, PRODUCTION_MEMORY_MB, Room, ServerApp, ServerId, ServerTls,
    StateCounts, Timestamp,
};

use crate::bounded::{First, Name};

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
    #[schema(value_type = String)]
    pub project: Name,
    #[schema(value_type = String)]
    pub revision: Name,
    /// `running`, `idle`, `frozen`, `waking` or `stopped` (for filling the server's disk, decision 0185), when the
    /// agent said it.
    #[schema(value_type = String)]
    pub state: OneLine<64>,
    /// When someone last opened it, as its router says; absent when its router has not seen it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_visit: Option<u64>,
    /// How long it may go unvisited before it freezes; absent when it never freezes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze_after_seconds: Option<u64>,
    /// The deployment production points at, while the server has no build of it and serves this one in its place
    /// (decision 0222).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands_in_for: Option<crate::ReportedStandIn>,
    /// That it went over its memory in the last 24 hours; absent when it did not, or from an agent that does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over_memory: Option<OverMemoryView>,
}

/// That an app went over its memory: as an agent says it of its own server, and as a deployment shows it of all that
/// serve it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct OverMemoryView {
    /// When it last did, in milliseconds since the Unix epoch.
    pub last: u64,
    /// The limit it had then.
    pub limit_mb: u64,
    /// How often in the last 24 hours.
    pub times: u64,
}

impl OverMemoryView {
    /// As the control plane keeps it when a server says it at `now`; none for a limit of nothing or for no times.
    pub fn kept(self, now: Timestamp) -> Option<OverMemory> {
        let Self { last, limit_mb, times } = self;
        (limit_mb > 0 && times > 0).then(|| OverMemory { last: Timestamp::told(last, now), limit_mb, times })
    }
}

impl From<OverMemory> for OverMemoryView {
    fn from(told: OverMemory) -> Self {
        Self { last: told.last.as_millis(), limit_mb: told.limit_mb, times: told.times }
    }
}

/// The body of `POST /v1/agent/apps`: everything the server serves now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AppsReport {
    #[schema(value_type = String)]
    pub server: Name,
    #[schema(value_type = Vec<ReportedApp>)]
    pub apps: First<ReportedApp, MOST_SERVED>,
    /// Each host's TLS/ACME standing from the router beside it (decision 0210), held as it is kept.
    #[serde(default, skip_serializing_if = "ServerTls::is_empty")]
    #[schema(value_type = Vec<crate::TlsHostStatus>)]
    pub tls: ServerTls,
    /// Whether the router beside it says that it answers an authority's challenge another router sent on where it
    /// lands: a server that does can get its certificate while a spread on it still starts. Absent when it does not say.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub answers_sent_on_challenges: bool,
    /// The stopped projects of which nothing runs on the server any more, each with the number of its stop. As many are
    /// read as apps are: one cut from the list would never be known to have ended.
    #[serde(default, skip_serializing_if = "First::is_empty")]
    #[schema(value_type = Vec<crate::EndedProject>)]
    pub stopped: First<crate::EndedProject, MOST_SERVED>,
}

/// The most apps one server's word is read for: more than one server holds, and few enough to keep.
pub const MOST_SERVED: usize = 5_000;

/// What a deployment's app is doing, as the server serving it last said (decision 0097).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AppView {
    /// `running`, `idle` (nobody has opened it for a minute, and it freezes when its time is up), `frozen` (the next
    /// visit wakes it), `waking`, or `failed` (its server stopped it, and `why` says so).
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
    /// Why it has failed, and what starts it again: its server stopped it for filling its disk (decision 0185).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// When it last went over its memory on any server serving it, the limit it had then, and how often in the last 24
    /// hours on all of them. Absent once that is 24 hours ago. It changes no state: an app started again is `running`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over_memory: Option<OverMemoryView>,
}

impl AppView {
    /// `app` at `now`, as `server` said it, and what every server serving it says together of its memory.
    pub fn of(server: &ServerId, app: &ServerApp, over_memory: Option<OverMemory>, now: Timestamp) -> Self {
        let may_freeze = app.freeze_after.is_some();
        Self {
            state: app.state(now).word().to_owned(),
            server: server.to_string(),
            last_visit: app.last_visit.filter(|_| may_freeze).map(Timestamp::as_millis),
            freeze_after_seconds: app.freeze_after.map(|after| after.as_secs()),
            freezes_in_seconds: app.freezes_in(now).map(|left| left.as_secs()),
            why: app.why().map(str::to_owned),
            over_memory: over_memory.map(Into::into),
        }
    }
}

fn zero(count: &u32) -> bool {
    *count == 0
}

/// How many of a server's apps run, idle, sleep, wake or were stopped for filling its disk, as it last said (decisions
/// 0097 and 0185); a state none is in is left out.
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
    #[serde(default, skip_serializing_if = "zero")]
    pub stopped: u32,
}

impl From<StateCounts> for StatesView {
    fn from(counts: StateCounts) -> Self {
        let StateCounts { running, idle, frozen, waking, stopped } = counts;
        Self { running, idle, frozen, waking, stopped }
    }
}

impl StatesView {
    /// `1 running, 2 frozen`; empty when it serves nothing.
    pub fn said(&self) -> String {
        let states = [
            (self.running, "running"),
            (self.idle, "idle"),
            (self.frozen, "frozen"),
            (self.waking, "waking"),
            (self.stopped, "stopped for filling the disk"),
        ];
        states
            .into_iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, state)| format!("{count} {state}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// How much of a server's memory is free, and how many more apps at Weft's own figures it holds, of the kinds its labels
/// let it take (decision 0097).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RoomView {
    /// Productions of 512 MB each.
    pub productions: u64,
    /// A project's previews, all its branches together, at 256 MB for each project.
    pub previews: u64,
    /// What its apps leave free. Absent only from a control plane from before it said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_mb: Option<u64>,
    /// Whether its agent holds an app to the memory its project says, so that one set to less than 256 MB fits where no
    /// other does.
    #[serde(default)]
    pub takes_memory: bool,
}

impl RoomView {
    /// Not even an app set to the least memory fits: new apps wait for another server.
    pub fn full(&self) -> bool {
        let fits_less = self.takes_memory && self.free_mb.is_some_and(|free| free >= Room::LEAST_MB);
        self.productions == 0 && self.previews == 0 && !fits_less
    }

    /// `1,800 MB free: room for 3 more productions (512 MB each) or 7 more projects' previews (256 MB each)`, or what
    /// less there is room for, on a server that carries `labels`.
    pub fn said(&self, labels: &[String]) -> String {
        if self.full() {
            return "full: new apps wait for another server".to_owned();
        }
        let each = |count: u64, one: &str, more: &str, mb: u64| match count {
            1 => format!("1 more {one} ({mb} MB)"),
            n => format!("{n} more {more} ({mb} MB each)"),
        };
        let productions = each(self.productions, "production", "productions", PRODUCTION_MEMORY_MB);
        let previews = each(self.previews, "project's previews", "projects' previews", PREVIEW_MEMORY_MB);
        let room = match (self.productions, self.previews) {
            (0, 0) => "room only for an app set to less memory".to_owned(),
            (0, _) if labels.iter().any(|label| label == "prod") => {
                format!("room for {previews}, and no production at {PRODUCTION_MEMORY_MB} MB")
            }
            (0, _) => format!("room for {previews}"),
            (_, 0) => format!("room for {productions}"),
            _ => format!("room for {productions} or {previews}"),
        };
        match self.free_mb {
            Some(free) => format!("{} MB free: {room}", grouped(free)),
            None => room,
        }
    }
}

/// `whole` as it is read: 1,800.
fn grouped(whole: u64) -> String {
    let digits = whole.to_string();
    let mut said = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            said.push(',');
        }
        said.push(digit);
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is said of a server with `free_mb` left that carries `labels`, counted as the control plane counts it.
    fn said(free_mb: u64, labels: &[&str], takes_memory: bool) -> String {
        let count = |label, mb| if labels.contains(&label) { free_mb / mb } else { 0 };
        let (productions, previews) = (count("prod", 512), count("preview", 256));
        let labels: Vec<String> = labels.iter().map(|&label| label.to_owned()).collect();
        RoomView { productions, previews, free_mb: Some(free_mb), takes_memory }.said(&labels)
    }

    const FULL: &str = "full: new apps wait for another server";
    const LESS: &str = "room only for an app set to less memory";

    #[test]
    fn says_what_is_free_and_which_apps_that_is_room_for() {
        let every = |free_mb| said(free_mb, &["build", "preview", "prod"], true);
        assert_eq!(
            every(1800),
            "1,800 MB free: room for 3 more productions (512 MB each) or 7 more projects' previews (256 MB each)"
        );
        assert_eq!(
            every(512),
            "512 MB free: room for 1 more production (512 MB) or 2 more projects' previews (256 MB each)"
        );
        for free_mb in [511, 300, 256] {
            let previews = "room for 1 more project's previews (256 MB), and no production at 512 MB";
            assert_eq!(every(free_mb), format!("{free_mb} MB free: {previews}"));
        }
        for free_mb in [255, 200, 128] {
            assert_eq!(every(free_mb), format!("{free_mb} MB free: {LESS}"));
        }
        assert_eq!((every(127), every(0)), (FULL.to_owned(), FULL.to_owned()));
        assert!(every(1_048_576).starts_with("1,048,576 MB free: room for 2048 more productions"));
    }

    #[test]
    fn leaves_out_the_kind_a_server_does_not_take() {
        let productions = |free_mb| said(free_mb, &["prod"], true);
        assert_eq!(productions(1800), "1,800 MB free: room for 3 more productions (512 MB each)");
        assert_eq!(productions(511), format!("511 MB free: {LESS}"));
        assert_eq!(productions(128), format!("128 MB free: {LESS}"));
        assert_eq!(productions(127), FULL);
        let previews = |free_mb| said(free_mb, &["build", "preview"], true);
        assert_eq!(previews(1800), "1,800 MB free: room for 7 more projects' previews (256 MB each)");
        assert_eq!(previews(300), "300 MB free: room for 1 more project's previews (256 MB)");
        assert_eq!(previews(200), format!("200 MB free: {LESS}"));
    }

    #[test]
    fn a_server_whose_agent_takes_no_figures_is_full_once_weft_s_own_do_not_fit() {
        let every = |free_mb| said(free_mb, &["preview", "prod"], false);
        assert_eq!(
            every(300),
            "300 MB free: room for 1 more project's previews (256 MB), and no production at 512 MB"
        );
        assert_eq!((every(255), every(128)), (FULL.to_owned(), FULL.to_owned()));
        assert_eq!(said(512, &["prod"], false), "512 MB free: room for 1 more production (512 MB)");
        assert_eq!(said(511, &["prod"], false), FULL);
    }

    #[test]
    fn a_control_plane_from_before_the_free_memory_is_said_makes_no_server_full_that_is_not() {
        let said = |room: serde_json::Value| serde_json::from_value::<RoomView>(room).unwrap().said(&[]);
        assert_eq!(
            said(serde_json::json!({"productions": 3, "previews": 7})),
            "room for 3 more productions (512 MB each) or 7 more projects' previews (256 MB each)"
        );
        assert_eq!(said(serde_json::json!({"productions": 0, "previews": 0})), FULL);
    }

    #[test]
    fn says_only_the_states_its_apps_are_in() {
        let states = StatesView { running: 1, frozen: 2, ..StatesView::default() };
        assert_eq!(states.said(), "1 running, 2 frozen");
        assert_eq!(StatesView::default().said(), "");
        let json = serde_json::to_value(&states).unwrap();
        assert_eq!(json, serde_json::json!({"running": 1, "frozen": 2}));
        let stopped = StatesView { running: 2, stopped: 1, ..StatesView::default() };
        assert_eq!(stopped.said(), "2 running, 1 stopped for filling the disk");
    }

    #[test]
    fn an_app_its_server_stopped_for_filling_its_disk_shows_as_failed_and_says_why() {
        let server = ServerId::parse("srv_1").unwrap();
        let app = ServerApp {
            project: weft_domain::ProjectId::parse("prj_1").unwrap(),
            revision: "rev_1".to_owned(),
            awake: weft_domain::Awake::Stopped,
            last_visit: None,
            freeze_after: None,
            stands_in_for: None,
            over_memory: None,
        };
        let view = AppView::of(&server, &app, None, Timestamp::from_millis(0));
        assert_eq!(view.state, "failed");
        assert_eq!(view.why.as_deref(), Some(weft_domain::STOPPED_WHY));
        let running = ServerApp { awake: weft_domain::Awake::Running, ..app };
        let json =
            serde_json::to_value(AppView::of(&server, &running, None, Timestamp::from_millis(0))).unwrap();
        assert!(json.get("why").is_none(), "a running app says no why: {json}");
    }
}
