use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use weft_testkit::TempDir;

use super::{CHECK, unheard};
use crate::Engine;

#[test]
fn a_check_starts_eight_commands_and_waits_for_each_before_its_word() {
    let dir = TempDir::new("check-children");
    let children = dir.path().join("children");
    let stand_in = dir.path().join("sh");
    std::fs::write(&stand_in, format!("#!/bin/sh\necho started >> '{}'\n", children.display())).unwrap();
    std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755)).unwrap();

    let ran = Command::new("/bin/sh").arg("-c").arg(CHECK).env("PATH", dir.path()).output().unwrap();

    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "weft-check\n");
    assert_eq!(std::fs::read_to_string(&children).unwrap().lines().count(), 8);
}

#[test]
fn under_gvisor_a_check_that_heard_nothing_says_where_a_runsc_that_works_comes_from() {
    let gvisor = Engine::Gvisor { platform: None };

    let said = unheard(&gvisor, "container", "");

    assert!(said.starts_with("a test container said \"\""), "{said}");
    assert!(said.contains("install runsc from gVisor's own repository"), "{said}");
}

#[test]
fn under_runc_a_check_that_heard_nothing_says_only_what_it_heard() {
    assert_eq!(unheard(&Engine::Runc, "build", "oops"), "a test build said \"oops\"");
}
