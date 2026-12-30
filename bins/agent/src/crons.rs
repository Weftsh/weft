//! Cron calls on this server (`weft_application::crons`, `specs/tla/CronFiring.tla`).
//!
//! Once a minute the agent reads the routing table, finds the production builds on this server, and calls
//! each cron whose time came round, through the router beside it: a GET to the cron's path on the
//! production host, as `vercel-cron/1.0`, with `Authorization: Bearer <CRON_SECRET>` when the revision has
//! that variable. The watermark (the last minute covered) is written to `<data>/crons.json` before any call
//! is made, so a restart never calls a minute twice. Each call carries the server's own key
//! (`<data>/local-key`, made here the first time), which lets it past the project's firewall (decision 0056). A cron
//! that runs a command runs it in a copy of the build instead (`cron_commands`, decision 0095).

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use weft_application::{DueCron, Production, clock_was_ahead, due_crons, minute_of, window};
use weft_contracts::{
    AgentLogLine, LOCAL_KEY_FILE, LOCAL_KEY_HEADER, RouteEnvironment, RouteMove, RoutingTable,
};
use weft_domain::{CronTask, DeploySpec, Timestamp};

use crate::cron_commands::{CRON_PROCESS, Running, skipped};
use crate::kept_file::read_if_there;

const WATERMARK: &str = "crons.json";
/// How long a cron's call may take: Vercel's longest function duration.
const CALL_LIMIT: Duration = Duration::from_secs(800);

#[derive(Debug, Serialize, Deserialize)]
struct Watermark {
    /// The last minute covered, counted from the Unix epoch.
    covered_through: u64,
}

pub(crate) struct Crons {
    data_dir: PathBuf,
    /// The router beside this agent: `http://127.0.0.1:8080`.
    router: String,
    http: ureq::Agent,
    /// The command crons running here, none started again while it runs.
    pub(crate) running: Arc<Running>,
}

impl Crons {
    pub(crate) fn new(data_dir: PathBuf, router: &str) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(CALL_LIMIT))
            .build()
            .into();
        let running = Arc::new(Running::at_start(&data_dir));
        Self { data_dir, router: router.trim_end_matches('/').to_owned(), http, running }
    }

    /// The minutes a check at `now` covers, or `None` when this minute is covered already. It may be, too, where the
    /// watermark is there and cannot be read: then nothing is due and it is written anew, for the next minute to go by.
    pub(crate) fn window(&self, now: Timestamp) -> Option<(u64, u64)> {
        match self.mark() {
            Ok(mark) => window(mark, minute_of(now)),
            Err(error) => {
                tracing::error!(path = WATERMARK, %error, "cannot read which minutes are covered: no cron runs this time");
                let anew = self.cover(minute_of(now));
                anew.unwrap_or_else(|error| tracing::error!(%error, "nor can that be written anew"));
                None
            }
        }
    }

    fn mark(&self) -> std::io::Result<Option<u64>> {
        let held = read_if_there(&self.data_dir.join(WATERMARK))?;
        Ok(held.and_then(|held| serde_json::from_slice::<Watermark>(&held).ok()).map(|w| w.covered_through))
    }

    /// Moves the watermark to the minute `through`.
    fn cover(&self, through: u64) -> Result<(), String> {
        let json = serde_json::to_vec(&Watermark { covered_through: through }).map_err(|e| e.to_string())?;
        let temp = self.data_dir.join(format!(".{WATERMARK}.tmp"));
        std::fs::write(&temp, json)
            .and_then(|()| std::fs::rename(&temp, self.data_dir.join(WATERMARK)))
            .map_err(|e| format!("cannot write {WATERMARK}, so no cron runs: {e}"))
    }

    /// When this server's clock was ahead and has been set right since the last check, a line saying so for each
    /// production here that has crons, by project and revision. Asked before `take`, which moves the watermark that
    /// says it.
    fn set_right(&self, table: &RoutingTable, now: Timestamp) -> Vec<(String, String, String)> {
        let ahead = self.mark().ok().flatten().and_then(|mark| clock_was_ahead(mark, minute_of(now)));
        let Some(minutes) = ahead else { return Vec::new() };
        let text = format!(
            "this server's clock was {minutes} minutes ahead and has been set right: a cron it ran early runs again at \
             its time"
        );
        let here = self.production_here(table).into_iter().filter(|(_, _, _, spec)| !spec.crons.is_empty());
        here.map(|(project, revision, _, _)| (project, revision, text.clone())).collect()
    }

    /// Moves the watermark to the end of `window`, then says which crons are due in it. If the watermark
    /// cannot be written, nothing is due: better a missed call than one made twice.
    pub(crate) fn take(
        &self,
        table: &RoutingTable,
        (after, through): (u64, u64),
    ) -> Result<Vec<DueCron>, String> {
        self.cover(through)?;
        let specs = self.production_here(table);
        let production =
            specs.iter().map(|(project, revision, host, spec)| Production { project, revision, host, spec });
        Ok(due_crons(production, after, through))
    }

    /// Calls one cron's path and says how it went, in a line for the project's logs.
    pub(crate) fn call(&self, due: &DueCron, path: &str, secret: Option<&str>) -> String {
        let started = Instant::now();
        let mut request = self
            .http
            .get(format!("{}{path}", self.router))
            .header("host", &due.host)
            .header("user-agent", "vercel-cron/1.0");
        if let Some(secret) = secret {
            request = request.header("authorization", format!("Bearer {secret}"));
        }
        // Without it, a project that lets in only the addresses it names would refuse its own crons.
        match self.local_key() {
            Ok(key) => request = request.header(LOCAL_KEY_HEADER, key),
            Err(error) => {
                tracing::warn!(
                    path = LOCAL_KEY_FILE,
                    %error,
                    "cannot read or make the key of this server's own requests"
                );
            }
        }
        match request.call() {
            Ok(response) => {
                format!(
                    "GET {path} answered {} in {} ms",
                    response.status().as_u16(),
                    started.elapsed().as_millis()
                )
            }
            Err(error) => format!("GET {path} failed: {error}"),
        }
    }

    /// The key this server's own requests carry (`own_key`).
    fn local_key(&self) -> std::io::Result<String> {
        own_key(&self.data_dir)
    }

    /// Each project's production build, if it was built on this server and this is its home, with the first host
    /// production answers on (its platform host comes before its custom domains).
    fn production_here(&self, table: &RoutingTable) -> Vec<(String, String, String, DeploySpec)> {
        let mut seen = BTreeSet::new();
        // A private project's production too (decision 0167): its router answers this server's own calls to it.
        table
            .every_route()
            .filter(|route| route.environment == RouteEnvironment::Production)
            // A spread's crons run at its home alone (decision 0178).
            .filter(|route| route.spread_from.is_none())
            // While an app moves, both servers route it: its crons run where it leaves until it has arrived, then
            // where it arrived, never at both (decision 0071).
            .filter(|route| {
                !matches!(route.moving, Some(RouteMove::Arriving { .. } | RouteMove::Forwarding { .. }))
            })
            .filter(|route| seen.insert(route.project.clone()))
            .filter_map(|route| {
                let path = self
                    .data_dir
                    .join("builds")
                    .join(&route.project)
                    .join(format!("{}.deploy.json", route.revision));
                let spec: DeploySpec = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
                Some((route.project.clone(), route.revision.clone(), route.host.clone(), spec))
            })
            .collect()
    }
}

/// The key this server's own requests carry (crons and background jobs): read from the data directory, or made
/// there the first time, readable by the agent's user alone (the router runs as it too), and put in place whole
/// or not at all.
pub(crate) fn own_key(data_dir: &std::path::Path) -> std::io::Result<String> {
    let path = data_dir.join(LOCAL_KEY_FILE);
    match std::fs::read_to_string(&path) {
        Ok(key) if !key.trim().is_empty() => return Ok(key.trim().to_owned()),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut random = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut random)?;
    let key: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let temp = data_dir.join(format!(".{LOCAL_KEY_FILE}.tmp"));
    let mut file =
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&temp)?;
    file.write_all(key.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&temp, &path)?;
    Ok(key)
}

impl crate::Agent {
    /// Calls the crons whose time came round since the last check, for the production builds on this
    /// server (`crons`), and runs the commands of those that run one (`cron_commands`). The calls and runs are on
    /// threads of their own; their handles are returned so a caller can wait for them, and the agent's loop lets
    /// them run. Routes come fresh from the control plane alone: while it cannot be reached, this server's
    /// production may have been started on another (decision 0177), so nothing is called and the watermark stays,
    /// and the first check that fetches a table calls each cron the minutes missed were due, once: late, never twice.
    pub fn run_crons(&self) -> Vec<std::thread::JoinHandle<()>> {
        let now = self.apps.now();
        let Some(window) = self.crons.window(now) else { return Vec::new() };
        let Ok((asked, _)) = self.client.routes() else { return Vec::new() };
        let table = self.routes_for_crons(asked);
        let set_right = self.crons.set_right(&table, now);
        let due = match self.crons.take(&table, window) {
            Ok(due) => due,
            Err(error) => {
                tracing::error!(%error, "no cron runs this time");
                return Vec::new();
            }
        };
        let at = now.as_millis();
        let line = move |project: String, revision: String, text: String| AgentLogLine {
            project,
            revision,
            process: CRON_PROCESS.to_owned(),
            at,
            text,
        };
        let note = move |due: &DueCron, text| line(due.project.clone(), due.revision.clone(), text);
        let said = set_right.into_iter().map(|(project, revision, text)| line(project, revision, text));
        self.apps.notes().lock().unwrap_or_else(std::sync::PoisonError::into_inner).extend(said);
        due.into_iter()
            .enumerate()
            .filter_map(|(index, due)| match due.task.clone() {
                CronTask::Path(path) => {
                    let secret = self.apps.env(&due.project, &due.revision).remove("CRON_SECRET");
                    let (crons, notes) = (Arc::clone(&self.crons), self.apps.notes());
                    Some(std::thread::spawn(move || {
                        let line = note(&due, crons.call(&due, &path, secret.as_deref()));
                        notes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(line);
                    }))
                }
                CronTask::Command(command) => {
                    let Some(place) = self.crons.running.take(&due.project, &command) else {
                        let line = note(&due, skipped(&command));
                        self.apps
                            .notes()
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .push(line);
                        return None;
                    };
                    // After its place is taken (`stopped`): the table this check began with may be from before the stop.
                    if self.stops_crons_of(&due.project) {
                        return None;
                    }
                    let (one_off, key) = (self.one_off(), format!("cron-{}-{index}", window.1));
                    Some(std::thread::spawn(move || {
                        one_off.run_cron(&due, &command, &key);
                        drop(place);
                    }))
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    fn at_minute(minute: u64) -> Timestamp {
        Timestamp::from_millis(minute * 60_000 + 7_000)
    }

    #[test]
    fn a_restarted_agent_never_covers_a_minute_twice() {
        let data = TempDir::new("agent-crons");
        let first = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
        let window = first.window(at_minute(100)).expect("a first check covers the current minute");
        assert_eq!(window, (99, 100));
        assert_eq!(first.take(&RoutingTable::default(), window), Ok(Vec::new()));
        // A restart in the same minute (CronFiringMC.must-fail-forgetful is the version that forgets).
        let restarted = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
        assert_eq!(restarted.window(at_minute(100)), None);
        assert_eq!(restarted.window(at_minute(103)), Some((100, 103)));
    }

    #[test]
    fn makes_the_servers_own_key_once_readable_by_its_user_alone() {
        use std::os::unix::fs::PermissionsExt;

        let data = TempDir::new("agent-crons");
        let crons = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
        let key = crons.local_key().unwrap();
        assert_eq!(key.len(), 64);
        assert!(key.bytes().all(|b| b.is_ascii_hexdigit()), "{key}");
        let mode = std::fs::metadata(data.path().join(LOCAL_KEY_FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let again = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
        assert_eq!(again.local_key().unwrap(), key, "kept, so the router and a restarted agent agree");
        assert_ne!(
            Crons::new(TempDir::new("agent-crons").path().to_path_buf(), "x").local_key().unwrap(),
            key
        );
    }

    #[test]
    fn calls_nothing_when_the_watermark_cannot_be_written() {
        let data = TempDir::new("agent-crons");
        let crons = Crons::new(data.path().join("missing"), "http://127.0.0.1:1");
        let refused = crons.take(&RoutingTable::default(), (99, 100)).unwrap_err();
        assert!(refused.contains("no cron runs"), "{refused}");
    }

    /// Builds of prj_1 and prj_2 on this server, each with a cron every minute.
    fn builds_with_a_cron(data: &TempDir) {
        for project in ["prj_1", "prj_2"] {
            let builds = data.path().join("builds").join(project);
            std::fs::create_dir_all(&builds).unwrap();
            let mut spec = DeploySpec::empty(weft_domain::ConfigKind::Vercel);
            let task = weft_domain::CronTask::Path("/api/tidy".to_owned());
            spec.crons.push(weft_domain::Cron { task, schedule: "* * * * *".to_owned() });
            std::fs::write(builds.join("rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
        }
    }

    #[test]
    fn a_clock_set_right_after_a_day_ahead_holds_no_cron_back_and_the_projects_logs_say_so() {
        let data = TempDir::new("agent-crons-clock");
        builds_with_a_cron(&data);
        let table: RoutingTable = serde_json::from_value(serde_json::json!({"routes": [
            {"host": "blog.weft.test", "project": "prj_2", "revision": "rev_1", "environment": "production"}
        ]}))
        .unwrap();
        let crons = Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1");
        let ahead = crons.window(at_minute(100 + 24 * 60)).unwrap();
        assert_eq!(crons.take(&table, ahead).unwrap().len(), 1);
        let right = crons.window(at_minute(100));
        assert_eq!(right, Some((99, 100)), "the minute it is now, not a day from now");
        let said = crons.set_right(&table, at_minute(100));
        let [(project, _, text)] = said.as_slice() else { panic!("{said:?}") };
        assert_eq!(project, "prj_2");
        assert!(text.starts_with("this server's clock was 1440 minutes ahead"), "{text}");
        assert_eq!(crons.take(&table, right.unwrap()).unwrap().len(), 1);
        assert!(crons.set_right(&table, at_minute(101)).is_empty(), "said once");
        assert_eq!(crons.window(at_minute(101)), Some((100, 101)));
    }

    #[test]
    fn runs_the_crons_of_each_production_this_server_is_home_to_and_none_of_a_spread() {
        let data = TempDir::new("agent-crons-spread");
        builds_with_a_cron(&data);
        let table: RoutingTable = serde_json::from_value(serde_json::json!({"routes": [
            {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production",
             "spread_from": "srv_home"},
            {"host": "blog.weft.test", "project": "prj_2", "revision": "rev_1", "environment": "production"}
        ]}))
        .unwrap();
        let due =
            Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1").take(&table, (99, 100)).unwrap();
        let hosts: Vec<&str> = due.iter().map(|due| due.host.as_str()).collect();
        assert_eq!(hosts, ["blog.weft.test"], "shop's crons run at its home alone");
    }

    #[test]
    fn runs_the_crons_of_an_app_that_is_moving_on_one_of_its_two_servers_at_a_time() {
        let data = TempDir::new("agent-crons-moving");
        let builds = data.path().join("builds").join("prj_1");
        std::fs::create_dir_all(&builds).unwrap();
        let mut spec = DeploySpec::empty(weft_domain::ConfigKind::Vercel);
        let task = weft_domain::CronTask::Command("npm run bill".to_owned());
        spec.crons.push(weft_domain::Cron { task, schedule: "* * * * *".to_owned() });
        std::fs::write(builds.join("rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
        let due = |moving: serde_json::Value| {
            let table: RoutingTable = serde_json::from_value(serde_json::json!({"routes": [
                {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1",
                 "environment": "production", "moving": moving}
            ]}))
            .unwrap();
            Crons::new(data.path().to_path_buf(), "http://127.0.0.1:1").take(&table, (99, 100)).unwrap().len()
        };
        let part = |part: &str| due(serde_json::json!({"part": part, "id": "mov_1", "to": "203.0.113.9"}));
        // The server it leaves, and the one it moves to: before the switch, then after it.
        assert_eq!((part("leaving"), part("arriving")), (1, 0));
        assert_eq!((part("forwarding"), part("arrived")), (0, 1));
        assert_eq!(due(serde_json::Value::Null), 1, "an app that is not moving");
    }
}

#[cfg(test)]
#[path = "crons_tests.rs"]
mod unread_tests;
