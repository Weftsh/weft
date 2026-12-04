//! `install/cli.sh`, the script that installs this command (decision 0060), run against a release laid out in a
//! folder as GitHub lays one out: it installs a build that matches the release's SHA256SUMS and nothing else.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use weft_testkit::TempDir;

const INSTALLER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../install/cli.sh");
const RELEASE_WORKFLOW: &str = include_str!("../../../.github/workflows/release.yml");
const VERSION: &str = "9.9.9";

/// The build the installer picks on this machine.
fn target() -> String {
    let system = if cfg!(target_os = "macos") { "apple-darwin" } else { "unknown-linux-musl" };
    format!("{}-{system}", std::env::consts::ARCH)
}

fn archive() -> String {
    format!("weft-cli-{VERSION}-{}.tar.gz", target())
}

fn sha256(path: &Path) -> String {
    let out = Command::new("sha256sum").arg(path).output().unwrap();
    String::from_utf8(out.stdout).unwrap().split(' ').next().unwrap().to_owned()
}

/// A release of a `weft` that says its version, with `sums` as its SHA256SUMS given the archive's real digest.
fn release(dir: &Path, sums: impl Fn(&str) -> String) -> PathBuf {
    let stage = dir.join("stage");
    std::fs::create_dir_all(&stage).unwrap();
    std::fs::write(stage.join("weft"), format!("#!/bin/sh\necho \"weft {VERSION}\"\n")).unwrap();
    std::fs::set_permissions(stage.join("weft"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let releases = dir.join("releases");
    let folder = releases.join(format!("v{VERSION}"));
    std::fs::create_dir_all(&folder).unwrap();
    let made = Command::new("tar")
        .arg("-czf")
        .arg(folder.join(archive()))
        .arg("-C")
        .arg(&stage)
        .arg("weft")
        .status()
        .unwrap();
    assert!(made.success());
    std::fs::write(folder.join("SHA256SUMS"), sums(&sha256(&folder.join(archive())))).unwrap();
    releases
}

fn install(dir: &Path, releases: &Path, version: Option<&str>) -> Output {
    let mut command = Command::new("sh");
    command
        .arg(INSTALLER)
        .env("WEFT_RELEASES_URL", format!("file://{}", releases.display()))
        .env("WEFT_INSTALL_DIR", dir.join("bin"))
        .env("HOME", dir)
        .env_remove("WEFT_VERSION");
    if let Some(version) = version {
        command.env("WEFT_VERSION", version);
    }
    command.output().unwrap()
}

fn said(out: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

#[test]
fn installs_weft_from_a_release_once_it_matches_its_checksum() {
    let dir = TempDir::new("cli-install");
    let releases = release(dir.path(), |digest| format!("0000  other.tar.gz\n{digest}  {}\n", archive()));
    let out = install(dir.path(), &releases, Some(VERSION));
    assert!(out.status.success(), "{}", said(&out));
    let installed = dir.path().join("bin/weft");
    assert_eq!(std::fs::metadata(&installed).unwrap().permissions().mode() & 0o777, 0o755);
    let text = said(&out);
    assert!(text.contains(&format!("Installed weft {VERSION} as {}", installed.display())), "{text}");
    assert!(text.contains("is not on your PATH"), "{text}");
    let again = install(dir.path(), &releases, Some(&format!("v{VERSION}")));
    assert!(again.status.success(), "a second install replaces the first: {}", said(&again));
    let names: Vec<_> =
        std::fs::read_dir(dir.path().join("bin")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["weft"], "nothing is left beside it");
}

#[test]
fn refuses_a_download_that_does_not_match_its_checksum() {
    let dir = TempDir::new("cli-install-tampered");
    let releases = release(dir.path(), |digest| {
        let wrong: String = digest.chars().rev().collect();
        format!("{wrong}  {}\n", archive())
    });
    let out = install(dir.path(), &releases, Some(VERSION));
    assert!(!out.status.success());
    assert!(said(&out).contains("does not match its SHA256SUMS"), "{}", said(&out));
    assert!(!dir.path().join("bin/weft").exists(), "nothing was installed");
}

#[test]
fn refuses_a_download_its_checksums_do_not_list() {
    let dir = TempDir::new("cli-install-unlisted");
    let releases =
        release(dir.path(), |digest| format!("{digest}  weft-cli-{VERSION}-another-target.tar.gz\n"));
    let out = install(dir.path(), &releases, Some(VERSION));
    assert!(!out.status.success());
    assert!(said(&out).contains("does not list"), "{}", said(&out));
    assert!(!dir.path().join("bin/weft").exists());
}

#[test]
fn asks_which_release_when_it_did_not_come_with_one() {
    let dir = TempDir::new("cli-install-unversioned");
    let releases = release(dir.path(), |digest| format!("{digest}  {}\n", archive()));
    let out = install(dir.path(), &releases, None);
    assert!(!out.status.success());
    assert!(said(&out).contains("say which release to install"), "{}", said(&out));
}

#[test]
fn every_build_the_installer_downloads_is_one_the_release_makes() {
    for target in [
        "x86_64-unknown-linux-musl",
        "aarch64-unknown-linux-musl",
        "x86_64-apple-darwin",
        "aarch64-apple-darwin",
    ] {
        assert!(RELEASE_WORKFLOW.contains(target), "the release does not build {target}");
    }
    for made in ["weft-cli-$VERSION-$target.tar.gz", "SHA256SUMS", "install/cli.sh", "@WEFT_VERSION@"] {
        assert!(RELEASE_WORKFLOW.contains(made), "the release does not make {made}");
    }
}
