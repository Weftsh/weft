use std::path::{Path, PathBuf};
use std::process::Command;

use weft_testkit::TempDir;

use super::AGENT_TRIAL;

/// A server's releases folder: `1.3.0` and `1.4.0`, the agent having just taken 1.4.0.
fn taken() -> TempDir {
    let dir = TempDir::new("agent-trial");
    for version in ["1.3.0", "1.4.0"] {
        std::fs::create_dir(dir.path().join(version)).unwrap();
    }
    std::os::unix::fs::symlink("1.4.0", dir.path().join("current")).unwrap();
    std::os::unix::fs::symlink("1.3.0", dir.path().join("previous")).unwrap();
    std::fs::write(dir.path().join("trial"), "1.4.0\n0\n").unwrap();
    dir
}

/// systemd starting the agent once: the script, then the start.
fn start(releases: &Path) -> String {
    let out =
        Command::new("/bin/sh").args(["-c", AGENT_TRIAL, "agent-trial"]).arg(releases).output().unwrap();
    assert!(out.status.success(), "it never holds a start back: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn link(releases: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_link(releases.join(name)).ok()
}

#[test]
fn a_release_on_trial_is_started_three_times_then_goes_back_to_the_one_before() {
    let dir = taken();
    for starts in 1..=3 {
        assert_eq!(start(dir.path()), "");
        let trial = std::fs::read_to_string(dir.path().join("trial")).unwrap();
        assert_eq!(trial, format!("1.4.0\n{starts}\n"));
        assert_eq!(link(dir.path(), "current"), Some("1.4.0".into()));
    }
    let said = start(dir.path());
    assert!(said.contains("went back to 1.3.0"), "{said}");
    assert_eq!(link(dir.path(), "current"), Some("1.3.0".into()));
    assert_eq!(link(dir.path(), "previous"), None, "never forward again");
    assert!(!dir.path().join("trial").exists());
    let went_back = std::fs::read_to_string(dir.path().join("went-back")).unwrap();
    assert_eq!(went_back, "1.4.0\nit was started three times and never called in\n", "as the agent reads it");
}

#[test]
fn a_release_that_called_in_is_left_alone() {
    let dir = taken();
    std::fs::remove_file(dir.path().join("trial")).unwrap();
    for _ in 0..5 {
        assert_eq!(start(dir.path()), "");
    }
    assert_eq!(link(dir.path(), "current"), Some("1.4.0".into()));
    assert_eq!(link(dir.path(), "previous"), Some("1.3.0".into()));
    assert!(!dir.path().join("went-back").exists());
}

#[test]
fn a_trial_of_a_release_that_never_became_current_counts_no_start_against_the_one_that_runs() {
    let dir = taken();
    // The power went after the agent noted the trial of 1.4.0 and before `current` moved to it.
    std::fs::remove_file(dir.path().join("current")).unwrap();
    std::os::unix::fs::symlink("1.3.0", dir.path().join("current")).unwrap();
    for _ in 0..5 {
        assert_eq!(start(dir.path()), "");
    }
    assert_eq!(link(dir.path(), "current"), Some("1.3.0".into()));
    assert!(!dir.path().join("trial").exists() && !dir.path().join("went-back").exists());
    assert_eq!(link(dir.path(), "previous"), Some("1.3.0".into()), "nothing was gone back from");
}

#[test]
fn with_nothing_to_go_back_to_it_still_says_the_release_did_not_run() {
    let dir = taken();
    std::fs::remove_file(dir.path().join("previous")).unwrap();
    std::fs::write(dir.path().join("trial"), "1.4.0\n3\n").unwrap();
    assert!(start(dir.path()).contains("none to go back to"));
    assert_eq!(link(dir.path(), "current"), Some("1.4.0".into()));
    assert!(!dir.path().join("trial").exists(), "the next starts are not counted again");
    assert!(dir.path().join("went-back").exists(), "the rollout hears it, and halts");
}

#[test]
fn a_count_it_cannot_read_starts_again_from_none() {
    let dir = taken();
    std::fs::write(dir.path().join("trial"), "1.4.0\n$(touch pwned)\n").unwrap();
    assert_eq!(start(dir.path()), "");
    assert_eq!(std::fs::read_to_string(dir.path().join("trial")).unwrap(), "1.4.0\n1\n");
    assert!(!dir.path().join("pwned").exists() && !Path::new("pwned").exists());
}

#[test]
fn a_trial_that_cannot_be_read_is_one_of_the_release_that_is_current() {
    // There for root too, and not to be read: a link to itself, and a file whose read fails as on a broken disk.
    for unreadable in [None, Some(Path::new("/proc/self/mem"))] {
        let dir = taken();
        let trial = dir.path().join("trial");
        std::fs::remove_file(&trial).unwrap();
        std::os::unix::fs::symlink(unreadable.unwrap_or(&trial), &trial).unwrap();
        for starts in 1..=3 {
            start(dir.path());
            assert_eq!(
                std::fs::read_to_string(&trial).unwrap(),
                format!("1.4.0\n{starts}\n"),
                "{unreadable:?}"
            );
        }
        assert!(start(dir.path()).contains("went back to 1.3.0"));
        assert_eq!(link(dir.path(), "current"), Some("1.3.0".into()));
    }
}

#[test]
fn a_trial_that_cannot_be_read_is_left_alone_where_no_release_is_current() {
    let dir = taken();
    let trial = dir.path().join("trial");
    std::fs::remove_file(&trial).unwrap();
    std::os::unix::fs::symlink(&trial, &trial).unwrap();
    std::fs::remove_file(dir.path().join("current")).unwrap();
    for _ in 0..5 {
        start(dir.path());
    }
    assert_eq!(link(dir.path(), "trial"), Some(trial));
    assert_eq!(link(dir.path(), "previous"), Some("1.3.0".into()), "nothing was gone back from");
}
