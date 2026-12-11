use std::time::Duration;

use super::*;

fn file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("xtask-dashboard-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("weft-control-plane")
}

#[test]
fn takes_a_control_plane_written_since_the_tests_started() {
    let program = file("written");
    let started = SystemTime::now() - Duration::from_secs(5);
    std::fs::write(&program, b"built").unwrap();
    assert!(written_since(&program, started));
    std::fs::remove_dir_all(program.parent().unwrap()).unwrap();
}

#[test]
fn builds_a_control_plane_written_before_the_tests_started_or_missing() {
    let program = file("older");
    std::fs::write(&program, b"built before").unwrap();
    let started = SystemTime::now() + Duration::from_secs(5);
    assert!(!written_since(&program, started), "a program from an earlier run is built again");
    std::fs::remove_dir_all(program.parent().unwrap()).unwrap();
    assert!(!written_since(&program, SystemTime::UNIX_EPOCH), "a missing program is built");
}
