//! Where the agent's lines go (decision 0172): `tracing`'s formatter, to standard error, one line per event with the
//! spans it is in, so each line about a job names it. No time (journald stamps each line) and no colour. A line the
//! output refuses is dropped: the formatter would say so with `eprintln!`, which panics once the disk is full and so
//! ends the loop that logged (CLAUDE.md, "Known fixes").

use tracing::Level;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;

/// What the agent and the libraries under it say: Weft's own from `info`, everything else from `warn`.
pub fn subscriber() -> impl tracing::Subscriber + Send + Sync {
    let lines = tracing_subscriber::fmt::layer()
        .without_time()
        .with_ansi(false)
        .with_target(false)
        .with_writer(std::io::stderr)
        .log_internal_errors(false);
    tracing_subscriber::registry().with(lines).with(said())
}

/// Weft's own lines from `info`; the libraries' (hyper's, h2's) from `warn`, so their tracing stays quiet.
fn said() -> Targets {
    Targets::new().with_default(Level::WARN).with_target("weft", Level::INFO)
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    /// Set in the copy of this test that the test starts with its standard error on `/dev/full`.
    const TO_A_FULL_DISK: &str = "WEFT_LINES_TO_A_FULL_DISK";

    #[test]
    fn a_line_a_full_disk_refuses_is_dropped_and_nothing_panics() {
        if std::env::var_os(TO_A_FULL_DISK).is_some() {
            tracing::subscriber::with_default(subscriber(), || {
                tracing::info_span!("job", id = "job_1").in_scope(|| tracing::warn!("failed"));
            });
            return;
        }
        // `--nocapture`, so what the test prints goes to the real standard error, as the agent's does.
        let ran = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "lines::tests::a_line_a_full_disk_refuses_is_dropped_and_nothing_panics"])
            .arg("--nocapture")
            .env(TO_A_FULL_DISK, "1")
            .stdout(Stdio::null())
            .stderr(std::fs::File::create("/dev/full").unwrap())
            .status()
            .unwrap();
        assert!(ran.success(), "writing a line to a full disk ended the test with {ran}");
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
