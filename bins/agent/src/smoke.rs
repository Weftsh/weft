//! Each preview this server builds, smoke-tested once its routing table routes the preview here (decision 0084):
//! `GET /` through the router beside the agent with the server's own key, told to the control plane, which keeps it on
//! the deployment and shows it in the pull request's comment; then its screenshot (`screenshot`), or why there is none,
//! in a second report that replaces the first. Pictures are taken one at a time by a loop of their own, so a Chrome
//! that never draws holds back what no preview answered.
//!
//! A preview built here leaves a note in `<data>/smoke/<deployment>.json`. It is the test's until the control plane has
//! taken what `GET /` answered (`told`), and the picture's from then on, so only one of the two loops has it and its
//! reports go in order, across a restart too. The note goes once the control plane takes its last report or refuses one
//! for good, or an hour after the build, when the preview never came to be routed here. What was found is written into
//! the note before it is told, so a control plane that cannot be reached is told later, without testing again.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use weft_contracts::{
    ErrorCode, LOCAL_KEY_FILE, LOCAL_KEY_HEADER, RouteEnvironment, RoutingTable, SmokeReport,
};
use weft_domain::{RevisionId, ScreenshotToken, SmokeTest, Timestamp};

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
    /// Whether the control plane has taken what `GET /` answered, and only the picture is left.
    #[serde(default)]
    told: bool,
}

/// What the control plane made of a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Report {
    Taken,
    Refused,
    /// It is out of reach: the note keeps the report, and it is told again.
    Later,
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
    let note =
        Note { project: project.to_owned(), revision, built_at: now.as_millis(), tested: None, told: false };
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
    /// Smoke-tests each preview built here that the routing table now routes here, and tells the control plane what
    /// `GET /` answered; says how many it took.
    pub fn smoke_test_previews(&self) -> usize {
        self.step_notes(false, |host, _, note| {
            if let Some(tested) = note.tested.take() {
                return tested;
            }
            let tested = self.front_page(host);
            tracing::info!(
                project = note.project,
                revision = note.revision,
                host,
                status = tested.status,
                millis = tested.millis,
                reason = tested.note,
                "smoke test of a preview"
            );
            tested
        })
    }

    /// Takes the screenshot of each preview whose answer the control plane has, one after the other, and tells it the
    /// picture's name or why there is none; says how many it took.
    pub fn photograph_previews(&self) -> usize {
        self.step_notes(true, |host, revision, note| {
            let mut tested = note.tested.take().unwrap_or_else(|| self.front_page(host));
            if !awaits_picture(&tested) {
                return tested;
            }
            match self.picture(host, revision) {
                Ok(token) => tested.screenshot = Some(token),
                Err(why) => tested.note = Some(why),
            }
            tracing::info!(
                project = note.project,
                revision = note.revision,
                host,
                // Of a screenshot not taken, what Chrome said, which may be the page's own words.
                reason = tested.note,
                "screenshot of a preview"
            );
            tested
        })
    }

    /// Takes each note that is the picture's (`told`), or each that is not, a step on with `work`; says how many
    /// reports the control plane took.
    fn step_notes(&self, told: bool, work: impl Fn(&str, &RevisionId, &mut Note) -> SmokeTest) -> usize {
        let dir = self.config.data_dir.join(NOTES);
        let Ok(entries) = std::fs::read_dir(&dir) else { return 0 };
        let notes: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect();
        notes.iter().filter(|path| self.step_note(&dir, path, told, &work)).count()
    }

    /// Takes the note at `path` a step on, once its preview is routed here: works, and tells the control plane.
    fn step_note(
        &self,
        dir: &Path,
        path: &Path,
        told: bool,
        work: impl Fn(&str, &RevisionId, &mut Note) -> SmokeTest,
    ) -> bool {
        // Gone since the folder was read: the other loop was done with it.
        let Ok(json) = std::fs::read(path) else { return false };
        let read = serde_json::from_slice::<Note>(&json).ok();
        let Some((mut note, revision)) =
            read.and_then(|note| RevisionId::parse(&note.revision).ok().map(|revision| (note, revision)))
        else {
            let _ = std::fs::remove_file(path);
            return false;
        };
        if note.told != told {
            return false;
        }
        // Read for each: the picture before it may have taken a minute.
        let Some(host) = self.last_routes().and_then(|table| routed_here(&table, &note)) else {
            if self.apps.now().as_millis().saturating_sub(note.built_at) > FORGET_AFTER_MS {
                let _ = std::fs::remove_file(path);
            }
            return false;
        };
        let tested = work(&host, &revision, &mut note);
        note.tested = Some(tested.clone());
        let _ = write(dir, &note);
        let picture_next = !told && awaits_picture(&tested);
        let report = self.tell_smoke_test(&note, tested);
        note.told = true;
        // A note that cannot be written goes: kept as it was, it would be told again every second.
        let kept = match report {
            Report::Later => true,
            Report::Taken => picture_next && write(dir, &note).is_ok(),
            Report::Refused => false,
        };
        if !kept {
            let _ = std::fs::remove_file(path);
        }
        report == Report::Taken
    }

    /// Tells the control plane what the test of `note` found.
    fn tell_smoke_test(&self, note: &Note, tested: SmokeTest) -> Report {
        let report = SmokeReport {
            server: self.config.server.as_str().into(),
            project: note.project.as_str().into(),
            revision: note.revision.as_str().into(),
            smoke: tested,
        };
        let Err(error) = self.client.smoke_test(&report) else { return Report::Taken };
        let (report, said) = match error.code {
            ErrorCode::Unavailable | ErrorCode::Internal => {
                (Report::Later, "the control plane is told later")
            }
            _ => (Report::Refused, "the control plane refused it"),
        };
        tracing::warn!(
            project = note.project,
            revision = note.revision,
            outcome = said,
            reason = %error.message,
            "smoke test of a preview: what it found was not taken"
        );
        report
    }

    /// `GET /` on `host` through the router, as the server's own request.
    fn front_page(&self, host: &str) -> SmokeTest {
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
            // Made for this one call.
            .max_idle_connections(0)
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
        let note = self
            .config
            .screenshot_image
            .is_none()
            .then(|| "no screenshot: this server takes none".to_owned());
        SmokeTest { status: Some(status), millis, note, screenshot: None }
    }

    /// The screenshot of `host`'s front page, a deployment of `revision`, or why there is none.
    fn picture(&self, host: &str, revision: &RevisionId) -> Result<ScreenshotToken, String> {
        let image = self.config.screenshot_image.as_deref().ok_or("no screenshot: this server takes none")?;
        let key = own_key(&self.config.data_dir)
            .map_err(|_| format!("no screenshot: no {LOCAL_KEY_FILE} to let Chrome in with"))?;
        let camera = Camera {
            data_dir: &self.config.data_dir,
            image,
            router: self.config.router.trim_end_matches('/'),
            images: self.images.as_deref(),
            runner: &*self.runner,
        };
        camera.take(host, revision, &key, || self.apps.now())
    }
}

/// Whether a preview answered and neither its picture nor why there is none is known yet.
fn awaits_picture(tested: &SmokeTest) -> bool {
    tested.status.is_some() && tested.note.is_none() && tested.screenshot.is_none()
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
