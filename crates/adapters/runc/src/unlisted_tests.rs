//! runc failing to say what runs, as it does for a moment on a server short of memory.

use std::path::PathBuf;

use weft_ports::{ProcessStatus, Runtime};

use super::tests::{build, fixture, spec};

/// Every container it knew once read as exited, and the agent stopped and made each again.
#[test]
fn says_it_cannot_tell_what_runs_when_runc_does_not_and_that_it_runs_once_runc_does() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    assert_eq!(runtime.processes().unwrap(), []);
    runtime.start(&spec("prj_1.rev_1.web", "sleep 60", &build(&fixture, "rev_1"))).unwrap();
    // A file where runc keeps what it knows: `runc list` fails, and the container runs on.
    let (state, away): (PathBuf, _) = (runtime.oci.state.clone(), fixture.dir.path().join("away"));
    std::fs::rename(&state, &away).unwrap();
    std::fs::write(&state, "").unwrap();
    let untold = runtime.processes().unwrap_err().to_string();
    std::fs::remove_file(&state).unwrap();
    std::fs::rename(&away, &state).unwrap();
    assert!(untold.starts_with("could not tell what runs here: "), "{untold}");
    assert_eq!(runtime.processes().unwrap(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
}
