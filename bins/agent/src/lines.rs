//! Where the agent's lines go (decision 0172): `tracing`'s formatter, to standard error, one line per event with the
//! spans it is in, so each line about a job names it. No time (journald stamps each line) and no colour. A line the
//! output refuses is dropped: the formatter would say so with `eprintln!`, which panics once the disk is full and so
//! ends the loop that logged (CLAUDE.md, "Known fixes").

use tracing::Level;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;

use crate::LinesLeaving;

/// What the agent and the libraries under it say: Weft's own from `info`, everything else from `warn`. `leaving` keeps
/// its own lines for the control plane, while that is on.
pub fn subscriber(leaving: LinesLeaving) -> impl tracing::Subscriber + Send + Sync {
    let lines = tracing_subscriber::fmt::layer()
        .without_time()
        .with_ansi(false)
        .with_target(false)
        .with_writer(std::io::stderr)
        .log_internal_errors(false);
    tracing_subscriber::registry().with(lines).with(leaving).with(said())
}

/// Weft's own lines from `info`; the libraries' (hyper's, h2's) from `warn`, so their tracing stays quiet.
fn said() -> Targets {
    Targets::new().with_default(Level::WARN).with_target("weft", Level::INFO)
}

#[cfg(test)]
mod tests {
    use std::process::{Command, ExitStatus, Stdio};

    use weft_testkit::TempDir;

    use super::*;
    use crate::Config;

    /// Set in the copy of a test that a test starts with its standard error on `/dev/full`.
    const TO_A_FULL_DISK: &str = "WEFT_LINES_TO_A_FULL_DISK";

    /// Runs the test `name` of this file again with its standard error on `/dev/full`: how that ended.
    fn again_on_a_full_disk(name: &str) -> ExitStatus {
        // `--nocapture`, so what the test prints goes to the real standard error, as the agent's does.
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("lines::tests::{name}"), "--nocapture"])
            .env(TO_A_FULL_DISK, "1")
            .stdout(Stdio::null())
            .stderr(std::fs::File::create("/dev/full").unwrap())
            .status()
            .unwrap()
    }

    #[test]
    fn a_line_a_full_disk_refuses_is_dropped_and_nothing_panics() {
        if std::env::var_os(TO_A_FULL_DISK).is_some() {
            tracing::subscriber::with_default(subscriber(LinesLeaving::default()), || {
                tracing::info_span!("job", id = "job_1").in_scope(|| tracing::warn!("failed"));
            });
            return;
        }
        let ran = again_on_a_full_disk("a_line_a_full_disk_refuses_is_dropped_and_nothing_panics");
        assert!(ran.success(), "writing a line to a full disk ended the test with {ran}");
    }

    #[test]
    fn an_agent_that_starts_on_a_full_disk_says_what_it_runs_in_and_does_not_panic() {
        if std::env::var_os(TO_A_FULL_DISK).is_some() {
            let data = TempDir::new("agent-starts-on-a-full-disk");
            let config = Config::from_env(|key| match key {
                "WEFT_CONTROL_PLANE" => Some("https://cp.example".to_owned()),
                "WEFT_AGENT_TOKEN" => Some("t".to_owned()),
                "WEFT_SERVER_ID" => Some("srv_1".to_owned()),
                "WEFT_RUNTIME" => Some("processes".to_owned()),
                "WEFT_DATA_DIR" => Some(data.path().display().to_string()),
                _ => None,
            });
            tracing::subscriber::with_default(subscriber(LinesLeaving::default()), || {
                crate::nofile_limit::raise_for_this_process();
                drop(crate::runtimes::chosen(&config.unwrap()).unwrap());
                assert_eq!(crate::runtimes::screenshots(None, true, true), None);
                assert_eq!(crate::runtimes::systems(None, true, true), None);
            });
            return;
        }
        let ran = again_on_a_full_disk(
            "an_agent_that_starts_on_a_full_disk_says_what_it_runs_in_and_does_not_panic",
        );
        assert!(ran.success(), "an agent that starts on a full disk ended with {ran}");
    }

    /// Lines of a crate that is not on the list never reach the control plane's operator (decision 0252).
    #[test]
    fn every_crate_of_wefts_that_writes_lines_here_is_on_the_agents_list() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let program = weft_domain::log_line::Program::Agent;
        let not_listed = weft_testkit::control_plane_log::crates_not_listed(program, folder);
        assert!(
            not_listed.is_empty(),
            "{not_listed:?} write lines: add them to `Program::crates_of_servers`"
        );
    }

    /// A line of a module that is refused is missing at the control plane, and nothing says so (decision 0252).
    #[test]
    fn every_module_of_the_agents_crates_may_be_the_origin_of_a_line() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let program = weft_domain::log_line::Program::Agent;
        let refused = weft_testkit::control_plane_log::modules_refused(program, folder);
        assert!(refused.is_empty(), "`Origin::of_server` takes no line of {refused:?}: name them otherwise");
    }

    #[test]
    fn says_weft_lines_from_info_and_other_libraries_lines_from_warn() {
        let said = said();
        assert!(said.would_enable("weft_agent::claimed", &Level::INFO));
        assert!(said.would_enable("weft::telemetry", &Level::INFO));
        assert!(!said.would_enable("h2::codec", &Level::INFO));
        assert!(said.would_enable("h2::codec", &Level::WARN));
    }
}
