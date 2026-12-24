//! A job's telemetry event (decision 0172), sent as product analytics under its project's team.

use std::process::{Command, Stdio};
use std::sync::Mutex;

use tracing::instrument::WithSubscriber;
use weft_adapter_fakes::MemoryProjects;
use weft_ports::ProjectStore;

use super::*;
use crate::fixtures::project;

/// What `forward` sent: the team, the event and what it carried.
type Sent = Vec<(String, String, BTreeMap<String, String>)>;

/// Runs `code` under the control plane's subscriber, then forwards what it passed on with `projects` known.
async fn sent_after(projects: &MemoryProjects, code: impl FnOnce()) -> Sent {
    let (subscriber, events, _) = subscriber();
    // The subscriber, and the layer's end of the channel with it, is dropped once `code` has run.
    tracing::subscriber::with_default(subscriber, code);
    let sent = Mutex::new(Vec::new());
    forward(events, projects, |team, event, properties| {
        sent.lock().unwrap().push((team.to_string(), event.to_owned(), properties));
    })
    .await;
    sent.into_inner().unwrap()
}

/// What `Traced` says as the queue ends a job, as it says it.
fn job_finished(project: &str) {
    tracing::info_span!("job", id = "job_1", kind = "build").in_scope(|| {
        tracing::warn!(reason = "exit status 1", "failed");
        tracing::info!(
            target: telemetry::TARGET,
            event = telemetry::JOB_FINISHED,
            kind = "build",
            outcome = "failed",
            attempts = 1_u32,
            seconds = 34_u64,
            project = %project,
        );
    });
}

#[tokio::test]
async fn sends_a_finished_job_under_its_projects_team_with_what_it_carries_and_never_why_it_failed() {
    let projects = MemoryProjects::default();
    projects.create(project("shop")).await.unwrap();
    let sent = sent_after(&projects, || job_finished("prj_shop")).await;
    let carried = BTreeMap::from(
        [
            ("attempts", "1"),
            ("kind", "build"),
            ("outcome", "failed"),
            ("project", "prj_shop"),
            ("seconds", "34"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned())),
    );
    assert_eq!(sent, [("team_a".to_owned(), "job.finished".to_owned(), carried)]);
}

#[tokio::test]
async fn sends_nothing_for_a_line_that_is_not_telemetry_nor_for_a_project_it_does_not_know() {
    let projects = MemoryProjects::default();
    projects.create(project("shop")).await.unwrap();
    let sent = sent_after(&projects, || {
        tracing::info!(event = "job.finished", project = "prj_shop", "a line like it, from elsewhere");
        job_finished("prj_gone");
        job_finished("not a project id");
    })
    .await;
    assert_eq!(sent, []);
}

/// Set in the copy of the next test that it starts with its standard error on `/dev/full`.
const TO_A_FULL_DISK: &str = "WEFT_LINES_TO_A_FULL_DISK";

#[test]
fn a_line_a_full_disk_refuses_is_dropped_and_nothing_panics() {
    if std::env::var_os(TO_A_FULL_DISK).is_some() {
        tracing::subscriber::with_default(subscriber().0, || job_finished("prj_shop"));
        return;
    }
    // `--nocapture`, so what the test prints goes to the real standard error, as the control plane's does.
    let ran = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "telemetry::tests::a_line_a_full_disk_refuses_is_dropped_and_nothing_panics"])
        .arg("--nocapture")
        .env(TO_A_FULL_DISK, "1")
        .stdout(Stdio::null())
        .stderr(std::fs::File::create("/dev/full").unwrap())
        .status()
        .unwrap();
    assert!(ran.success(), "writing a line to a full disk ended the test with {ran}");
}

/// Set in the copy of the next test that it starts to have what its standard error got.
const TO_BE_READ: &str = "WEFT_LINES_TO_BE_READ";

#[tokio::test]
async fn the_log_has_a_librarys_warnings_and_no_word_of_the_statements_a_request_ran() {
    if std::env::var_os(TO_BE_READ).is_some() {
        let request = async {
            let (summary, elapsed_secs) = ("SELECT counted", 0.5);
            tracing::debug!(target: "sqlx::query", summary, elapsed_secs);
            tracing::info!(target: "sqlx::query", summary, elapsed_secs);
            tracing::warn!(target: "sqlx::query", elapsed_secs, "slow statement");
            tracing::info!("a line of Weft's own");
        };
        let (subscriber, _events, _logs) = subscriber();
        let ((), waited) = crate::timing::counted(request).with_subscriber(subscriber).await;
        assert_eq!(waited.statements, 3, "each is counted all the same");
        return;
    }
    let ran = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--nocapture"])
        .arg("telemetry::tests::the_log_has_a_librarys_warnings_and_no_word_of_the_statements_a_request_ran")
        .env(TO_BE_READ, "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{said}");
    let lines: Vec<&str> =
        said.lines().filter(|line| line.contains("INFO") || line.contains("WARN")).collect();
    let [slow, own] = lines.as_slice() else { panic!("two lines: {said}") };
    assert!(slow.contains("slow statement") && own.contains("a line of Weft's own"), "{said}");
    assert!(!said.contains("SELECT"), "{said}");
}

#[test]
fn says_weft_lines_from_info_and_other_libraries_lines_from_warn() {
    let said = said();
    assert!(said.would_enable("weft_application::traced_jobs", &Level::INFO));
    assert!(said.would_enable("weft::telemetry", &Level::INFO));
    assert!(!said.would_enable("sqlx::query", &Level::INFO));
    assert!(said.would_enable("sqlx::query", &Level::WARN));
}
