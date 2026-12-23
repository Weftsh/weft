//! Each preview this server builds, smoke-tested once its routing table routes the preview here (decision 0084):
//! `GET /` through the router beside the agent with the server's own key, then a screenshot (`screenshot`), told to
//! the control plane, which keeps it on the deployment and shows it in the pull request's comment.
//!
//! A preview built here leaves a note in `<data>/smoke/<deployment>.json`. The note goes once the control plane takes
//! its report or refuses it for good, or an hour after the build, when the preview never came to be routed here.
//! What the test found is written into the note before it is told, so a control plane that cannot be reached is
//! told later, without testing again.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use weft_contracts::{
    ErrorCode, LOCAL_KEY_FILE, LOCAL_KEY_HEADER, RouteEnvironment, RoutingTable, SmokeReport,
};
use weft_domain::{RevisionId, SmokeTest, Timestamp};

use crate::Agent;
use crate::crons::own_key;
use crate::screenshot::Camera;

const NOTES: &str = "smoke";
/// How long `GET /` may take to answer.
const ANSWER_LIMIT: Duration = Duration::from_secs(30);
/// How long a note waits for its preview to be routed here.
const FORGET_AFTER_MS: u64 = 3_600_000;
const USER_AGENT: &str = "weft-smoke-test/1.0";

#[derive(Debug, Serialize, Deserialize)]
struct Note {
    project: String,
    /// Checked as a deployment's id when the note is made.
    revision: String,
    /// When the preview was built here, by the agent's clock, in milliseconds.
    built_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tested: Option<SmokeTest>,
}

/// Whether a deployment just started here is smoke-tested once it is routed here: a preview is, whether it was built
/// here or on one of the team's build servers (decision 0094), unless it is a rebuild taken from the team's bucket,
/// which was smoke-tested where it was first built.
pub(crate) fn due(production: bool, built_here: bool, rebuild: bool) -> bool {
    !production && (built_here || !rebuild)
}

/// Notes that `revision` of `project`, a preview just built and started here, is to be smoke-tested once it is
/// routed here.
pub(crate) fn later(data_dir: &Path, project: &str, revision: &str, now: Timestamp) -> Result<(), String> {
    let revision = RevisionId::parse(revision).map_err(|e| e.to_string())?.to_string();
    let note = Note { project: project.to_owned(), revision, built_at: now.as_millis(), tested: None };
    write(&data_dir.join(NOTES), &note).map_err(|e| format!("cannot note its smoke test: {e}"))
}

fn write(dir: &Path, note: &Note) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let json = serde_json::to_vec(note).map_err(std::io::Error::other)?;
    let temp = dir.join(format!(".{}.json.tmp", note.revision));
    std::fs::write(&temp, json)?;
    std::fs::rename(temp, dir.join(format!("{}.json", note.revision)))
}

impl Agent {
    /// Smoke-tests each preview built here that the routing table now routes here, and tells the control plane how
    /// it went; says how many it took.
    pub fn smoke_test_previews(&self) -> usize {
        let dir = self.config.data_dir.join(NOTES);
        let Ok(entries) = std::fs::read_dir(&dir) else { return 0 };
        let notes: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect();
        let (table, now) = (self.last_routes(), self.apps.now());
        notes.iter().filter(|path| self.smoke_test(&dir, path, table.as_ref(), now)).count()
    }

    /// Takes the note at `path` a step on: tests its preview once it is routed here, and tells the control plane.
    fn smoke_test(&self, dir: &Path, path: &Path, table: Option<&RoutingTable>, now: Timestamp) -> bool {
        let read = std::fs::read(path).ok().and_then(|json| serde_json::from_slice::<Note>(&json).ok());
        let Some((mut note, revision)) =
            read.and_then(|note| RevisionId::parse(&note.revision).ok().map(|revision| (note, revision)))
        else {
            let _ = std::fs::remove_file(path);
            return false;
        };
        let Some(host) = table.and_then(|table| routed_here(table, &note)) else {
            if now.as_millis().saturating_sub(note.built_at) > FORGET_AFTER_MS {
                let _ = std::fs::remove_file(path);
            }
            return false;
        };
        let tested = match note.tested.take() {
            Some(tested) => tested,
            None => {
                let tested = self.front_page(&host, &revision);
                tracing::info!(
                    project = note.project,
                    revision = note.revision,
                    host,
                    status = tested.status,
                    millis = tested.millis,
                    // Of a screenshot not taken, what Chrome said, which may be the page's own words.
                    reason = tested.note,
                    "smoke test of a preview"
                );
                tested
            }
        };
        note.tested = Some(tested.clone());
        let _ = write(dir, &note);
        self.tell_smoke_test(path, &note, tested)
    }

    /// Tells the control plane what the test of the note at `path` found. The note goes once it is taken or refused.
    fn tell_smoke_test(&self, path: &Path, note: &Note, tested: SmokeTest) -> bool {
        let report = SmokeReport {
            server: self.config.server.as_str().into(),
            project: note.project.as_str().into(),
            revision: note.revision.as_str().into(),
            smoke: tested,
        };
        match self.client.smoke_test(&report) {
            Ok(()) => {
                let _ = std::fs::remove_file(path);
                true
            }
            Err(error) if matches!(error.code, ErrorCode::Unavailable | ErrorCode::Internal) => {
                tracing::warn!(
                    project = note.project,
                    revision = note.revision,
                    reason = %error.message,
                    "smoke test of a preview: the control plane is told later"
                );
                false
            }
            Err(error) => {
                tracing::warn!(
                    project = note.project,
                    revision = note.revision,
                    reason = %error.message,
                    "smoke test of a preview: the control plane refused it"
                );
                let _ = std::fs::remove_file(path);
                false
            }
        }
    }

    /// `GET /` on `host` through the router, as the server's own request, then its screenshot when it answered.
    fn front_page(&self, host: &str, revision: &RevisionId) -> SmokeTest {
        let key = own_key(&self.config.data_dir);
        if let Err(error) = &key {
            tracing::warn!(
                path = LOCAL_KEY_FILE,
                %error,
                "cannot read or make the key of this server's own requests"
            );
        }
        let http: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(ANSWER_LIMIT))
            .build()
            .into();
        let router = self.config.router.trim_end_matches('/');
        let mut request =
            http.get(format!("{router}/")).header("host", host).header("user-agent", USER_AGENT);
        if let Ok(key) = &key {
            request = request.header(LOCAL_KEY_HEADER, key);
        }
        let started = Instant::now();
        let answered = request.call();
        let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let status = match answered {
            Ok(response) => response.status().as_u16(),
            Err(ureq::Error::Timeout(_)) => {
                let note = format!("nothing answered in {} s", ANSWER_LIMIT.as_secs());
                return SmokeTest { status: None, millis, note: Some(note), screenshot: None };
            }
            Err(error) => {
                return SmokeTest { status: None, millis, note: Some(error.to_string()), screenshot: None };
            }
        };
        let shot = match (&self.config.screenshot_image, &key) {
            (None, _) => Err("no screenshot: this server takes none".to_owned()),
            (Some(_), Err(_)) => Err(format!("no screenshot: no {LOCAL_KEY_FILE} to let Chrome in with")),
            (Some(image), Ok(key)) => {
                let camera = Camera {
                    data_dir: &self.config.data_dir,
                    image,
                    router,
                    images: self.images.as_deref(),
                    runner: &*self.runner,
                };
                camera.take(host, revision, key, || self.apps.now())
            }
        };
        match shot {
            Ok(token) => SmokeTest { status: Some(status), millis, note: None, screenshot: Some(token) },
            Err(why) => SmokeTest { status: Some(status), millis, note: Some(why), screenshot: None },
        }
    }
}

/// The first host the routing table routes to the note's preview on this server; none while it is moving.
fn routed_here(table: &RoutingTable, note: &Note) -> Option<String> {
    table
        .routes
        .iter()
        .find(|route| {
            route.environment == RouteEnvironment::Preview
                && route.project == note.project
                && route.revision == note.revision
                && route.moving.is_none()
        })
        .map(|route| route.host.clone())
}

#[cfg(test)]
#[path = "smoke_tests.rs"]
mod tests;
