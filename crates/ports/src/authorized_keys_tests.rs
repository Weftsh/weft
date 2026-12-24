use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

const WEFT: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIWeftKey1 weft@srv_1";
const OWN: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOwnerKey owner@laptop";

/// A home of its own for one test, removed when it ends.
struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self::within(&std::env::temp_dir(), &NEXT)
    }

    /// The first in `base` that is made afresh: a test that was killed may have left one under this process's id.
    fn within(base: &Path, next: &AtomicU64) -> Self {
        loop {
            let n = next.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("weft-keys-{}-{n}", std::process::id()));
            match std::fs::create_dir(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                made => {
                    made.unwrap();
                    return Self(path);
                }
            }
        }
    }

    fn file(&self) -> PathBuf {
        self.0.join(".ssh/authorized_keys")
    }

    fn holding(text: &str) -> Self {
        let home = Self::new();
        std::fs::create_dir_all(home.0.join(".ssh")).unwrap();
        std::fs::write(home.file(), text).unwrap();
        home
    }

    fn read(&self) -> Option<String> {
        std::fs::read_to_string(self.file()).ok()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs the edit's script with a real `sh`, as an adapter's server would.
fn run(edit: KeyEdit<'_>, home: &Path) {
    let script = edit.script().unwrap();
    let mut child = Command::new("sh")
        .arg("-s")
        .env("HOME", home)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(child.stdin.as_mut().unwrap(), script.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn adding_appends_the_line_once_and_keeps_every_other() {
    let added = KeyEdit::Add(WEFT).apply(&format!("{OWN}\n")).unwrap();
    assert_eq!(added, format!("{OWN}\n{WEFT}\n"));
    assert_eq!(KeyEdit::Add(WEFT).apply(&added).unwrap(), added);
}

#[test]
fn dropping_removes_every_line_that_holds_the_key_whatever_its_comment() {
    let key = WEFT.split(' ').nth(1).unwrap();
    let text = format!("{WEFT}\n{OWN}\nfrom=\"10.0.0.1\" ssh-ed25519 {key} renamed\n{WEFT}\n");
    assert_eq!(KeyEdit::Drop(WEFT).apply(&text).unwrap(), format!("{OWN}\n"));
}

#[test]
fn refuses_a_line_that_is_not_a_plain_public_key() {
    for line in [
        "ssh-ed25519 AAAA weft@srv_1'; rm -rf ~; '",
        "ssh-ed25519 AAAA $(reboot)",
        "ssh-ed25519 AAAA weft@srv_1\nssh-rsa BBBB evil",
        "command=\"sh\" ssh-ed25519 AAAA weft@srv_1",
        "ssh-ed25519",
        "AAAA weft@srv_1",
        "",
    ] {
        assert_eq!(KeyEdit::Add(line).script(), None, "{line}");
        assert_eq!(KeyEdit::Drop(line).apply(""), None, "{line}");
    }
}

#[test]
fn a_script_says_what_it_does_on_its_first_line() {
    for edit in [KeyEdit::Add(WEFT), KeyEdit::Drop(WEFT)] {
        let script = edit.script().unwrap();
        assert_eq!(KeyEdit::read(script.as_bytes()), Some(edit));
    }
    assert_eq!(KeyEdit::read(b"bash -s"), None);
}

#[test]
fn the_script_leaves_the_file_as_apply_says_whatever_it_held() {
    let key = WEFT.split(' ').nth(1).unwrap();
    let texts = [
        String::new(),
        "\n".to_owned(),
        format!("{OWN}\n"),
        OWN.to_owned(),
        format!("{OWN}\r\n# a comment\n\n"),
        format!("{WEFT}\n{OWN}\n{WEFT}\n"),
        format!("from=\"10.0.0.1\"\tssh-ed25519 {key} renamed\n{OWN}\n"),
    ];
    for text in &texts {
        for edit in [KeyEdit::Add(WEFT), KeyEdit::Drop(WEFT)] {
            let home = Home::holding(text);
            run(edit, &home.0);
            assert_eq!(home.read().unwrap(), edit.apply(text).unwrap(), "{edit:?} on {text:?}");
        }
    }
}

#[test]
fn adding_makes_the_folder_and_file_only_their_owner_may_read() {
    let home = Home::new();
    run(KeyEdit::Add(WEFT), &home.0);
    assert_eq!(home.read().unwrap(), format!("{WEFT}\n"));
    assert_eq!((mode(&home.0.join(".ssh")), mode(&home.file())), (0o700, 0o600));
}

#[test]
fn dropping_from_no_file_leaves_none() {
    let home = Home::new();
    run(KeyEdit::Drop(WEFT), &home.0);
    assert_eq!(home.read(), None);
}

#[test]
fn keeps_the_files_mode_and_writes_through_a_symlink() {
    let home = Home::holding(&format!("{OWN}\n"));
    std::fs::set_permissions(home.file(), std::fs::Permissions::from_mode(0o644)).unwrap();
    let real = home.0.join("keys");
    std::fs::rename(home.file(), &real).unwrap();
    std::os::unix::fs::symlink(&real, home.file()).unwrap();
    run(KeyEdit::Add(WEFT), &home.0);
    assert!(std::fs::symlink_metadata(home.file()).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(&real).unwrap(), format!("{OWN}\n{WEFT}\n"));
    assert_eq!(mode(&real), 0o644);
    let left: Vec<_> =
        std::fs::read_dir(&home.0).unwrap().filter_map(Result::ok).map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 2, "no temporary file is left: {left:?}");
}

/// The machine gives a process id again, so a test that was killed may have left its home under this one's name.
#[test]
fn a_home_never_starts_in_what_a_killed_test_left() {
    let base = Home::new();
    let left = base.0.join(format!("weft-keys-{}-0", std::process::id()));
    std::fs::create_dir_all(left.join(".ssh")).unwrap();
    std::fs::write(left.join(".ssh/authorized_keys"), OWN).unwrap();
    let home = Home::within(&base.0, &AtomicU64::new(0));
    assert_eq!(home.read(), None);
    assert_eq!(std::fs::read_to_string(left.join(".ssh/authorized_keys")).unwrap(), OWN, "not ours to take");
}
