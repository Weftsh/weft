//! Where the router's lines go, as the agent's do (decision 0172): `tracing`'s formatter, to standard error, one line
//! per event. No time (journald stamps each line) and no colour. A line the output refuses is dropped: the formatter
//! would say so with `eprintln!`, which panics once the disk is full and so ends the duty that spoke (`duties.rs`).

use tracing::Level;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;

pub use crate::lines_leaving::LinesLeaving;

/// What the router and the libraries under it say: Weft's own from `info`, everything else from `warn`. `leaving` hands
/// its own lines to the agent, while that asks for them.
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
    use std::process::{Command, Stdio};

    use super::*;

    /// Set in the copy of the test that the test starts with its standard error on `/dev/full`.
    const TO_A_FULL_DISK: &str = "WEFT_LINES_TO_A_FULL_DISK";

    #[test]
    fn a_line_a_full_disk_refuses_is_dropped_and_nothing_panics() {
        if std::env::var_os(TO_A_FULL_DISK).is_some() {
            tracing::subscriber::with_default(subscriber(LinesLeaving::default()), || {
                tracing::error!(error = "no space left", "cannot write all of the load report");
            });
            return;
        }
        // `--nocapture`, so what the test prints goes to the real standard error, as the router's does.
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

    /// Lines of a crate that is not on the list never reach the control plane's operator (decision 0252).
    #[test]
    fn every_crate_of_wefts_that_writes_lines_here_is_on_the_routers_list() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let program = weft_domain::log_line::Program::Router;
        let not_listed = weft_testkit::control_plane_log::crates_not_listed(program, folder);
        assert!(
            not_listed.is_empty(),
            "{not_listed:?} write lines: add them to `Program::crates_of_servers`"
        );
    }

    /// A line of a module that is refused is missing at the control plane, and nothing says so (decision 0252).
    #[test]
    fn every_module_of_the_routers_crates_may_be_the_origin_of_a_line() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let program = weft_domain::log_line::Program::Router;
        let refused = weft_testkit::control_plane_log::modules_refused(program, folder);
        assert!(refused.is_empty(), "`Origin::of_server` takes no line of {refused:?}: name them otherwise");
    }

    #[test]
    fn says_weft_lines_from_info_and_other_libraries_lines_from_warn() {
        let said = said();
        assert!(said.would_enable("weft_router::proxy", &Level::INFO));
        assert!(!said.would_enable("h2::codec", &Level::INFO));
        assert!(said.would_enable("h2::codec", &Level::WARN));
    }
}
