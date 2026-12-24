//! The install's release check, run (decision 0189): `fetch_release` in bash against a release in a folder, which curl
//! reads as a `file://` address as it reads a release host's, signed as the Release workflow signs one, with a key
//! openssl makes here.

use std::path::{Path, PathBuf};
use std::process::Command;

use weft_testkit::TempDir;

use super::FETCH_RELEASE;

const ARCHIVE: &str = "weft-0.1.0-x86_64-unknown-linux-musl.tar.gz";

fn run(program: &str, args: &[&str], dir: &Path) {
    let out = Command::new(program).args(args).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// An Ed25519 key made by openssl, and its public half as the control plane writes it into a script: raw, in hex.
fn key(dir: &Path, name: &str) -> (PathBuf, String) {
    let pem = dir.join(format!("{name}.pem"));
    run("openssl", &["genpkey", "-algorithm", "ed25519", "-out", pem.to_str().unwrap()], dir);
    let der = Command::new("openssl")
        .args(["pkey", "-in", pem.to_str().unwrap(), "-pubout", "-outform", "DER"])
        .output()
        .unwrap();
    assert!(der.status.success() && der.stdout.len() == 44, "an Ed25519 public key is 44 bytes of DER");
    let raw = &der.stdout[12..];
    (pem, raw.iter().map(|b| format!("{b:02x}")).collect())
}

/// A release as the Release workflow lays one out: the archive, `SHA256SUMS` by `sha256sum`, and, with a key, its
/// signature (`openssl pkeyutl -sign -rawin`).
fn publish(release: &Path, archive: &str, signer: Option<&Path>) {
    std::fs::create_dir_all(release).unwrap();
    std::fs::write(release.join(ARCHIVE), archive).unwrap();
    sums(release);
    if let Some(pem) = signer {
        let pem = pem.to_str().unwrap();
        run(
            "openssl",
            &["pkeyutl", "-sign", "-inkey", pem, "-rawin", "-in", "SHA256SUMS", "-out", "SHA256SUMS.sig"],
            release,
        );
    }
}

fn sums(release: &Path) {
    let out = Command::new("sha256sum").arg(ARCHIVE).current_dir(release).output().unwrap();
    assert!(out.status.success());
    std::fs::write(release.join("SHA256SUMS"), out.stdout).unwrap();
}

struct Fetched {
    /// The script went on past the check.
    went_on: bool,
    said: String,
    archive: Option<String>,
}

/// `fetch_release` as the install calls it, with `key` written in (empty for a control plane built without it).
fn fetch(release: &Path, key: &str) -> Fetched {
    let into = TempDir::new("install-release-into");
    let script =
        format!("set -euo pipefail\n{FETCH_RELEASE}fetch_release \"$1\" \"$2\" \"$3\" \"$4\"\necho went on");
    let url = format!("file://{}", release.display());
    let out = Command::new("bash")
        .env("LC_ALL", "C")
        .arg("-c")
        .arg(script)
        .args(["install", &url, ARCHIVE, into.path().to_str().unwrap(), key])
        .output()
        .unwrap();
    Fetched {
        went_on: out.status.success() && String::from_utf8_lossy(&out.stdout).contains("went on"),
        said: String::from_utf8_lossy(&out.stderr).into_owned(),
        archive: std::fs::read_to_string(into.path().join(ARCHIVE)).ok(),
    }
}

#[test]
fn takes_a_release_whose_sums_weft_signed() {
    let dir = TempDir::new("install-release");
    let (weft, public) = key(dir.path(), "weft");
    let release = dir.path().join("v0.1.0");
    publish(&release, "weft's agent and router", Some(&weft));
    let fetched = fetch(&release, &public);
    assert!(fetched.went_on, "{}", fetched.said);
    assert_eq!(fetched.archive.as_deref(), Some("weft's agent and router"));
    assert_eq!(fetched.said, "", "nothing to say of a release that checks out");
}

#[test]
fn refuses_sums_a_release_host_rewrote_to_match_an_archive_of_its_own() {
    let dir = TempDir::new("install-release");
    let (weft, public) = key(dir.path(), "weft");
    let release = dir.path().join("v0.1.0");
    publish(&release, "weft's agent and router", Some(&weft));
    // Whoever answers for the release host swaps the archive and writes sums to match; Weft's signature stays.
    std::fs::write(release.join(ARCHIVE), "an agent of their own").unwrap();
    sums(&release);
    let fetched = fetch(&release, &public);
    assert!(!fetched.went_on, "the install went on with an archive Weft never signed");
    assert!(
        fetched.said.contains("/SHA256SUMS is not signed with Weft's release key: nothing was installed"),
        "{}",
        fetched.said
    );
}

#[test]
fn refuses_a_release_signed_with_another_key() {
    let dir = TempDir::new("install-release");
    let (_, public) = key(dir.path(), "weft");
    let (theirs, _) = key(dir.path(), "theirs");
    let release = dir.path().join("v0.1.0");
    publish(&release, "an agent of their own", Some(&theirs));
    let fetched = fetch(&release, &public);
    assert!(!fetched.went_on);
    assert!(fetched.said.contains("is not signed with Weft's release key"), "{}", fetched.said);
}

#[test]
fn refuses_a_release_with_no_signature() {
    let dir = TempDir::new("install-release");
    let (_, public) = key(dir.path(), "weft");
    let release = dir.path().join("v0.1.0");
    publish(&release, "an agent of their own", None);
    let fetched = fetch(&release, &public);
    assert!(!fetched.went_on);
    assert!(
        fetched.said.contains("has no SHA256SUMS.sig to check against Weft's signature"),
        "{}",
        fetched.said
    );
}

#[test]
fn refuses_an_archive_the_signed_sums_do_not_list_as_it_is() {
    let dir = TempDir::new("install-release");
    let (weft, public) = key(dir.path(), "weft");
    let release = dir.path().join("v0.1.0");
    publish(&release, "weft's agent and router", Some(&weft));
    std::fs::write(release.join(ARCHIVE), "an agent of their own").unwrap();
    let fetched = fetch(&release, &public);
    assert!(!fetched.went_on);
    assert!(fetched.said.contains(&format!("{ARCHIVE} does not match")), "{}", fetched.said);
}

#[test]
fn checks_the_sums_alone_and_says_so_for_a_control_plane_built_without_weft_s_key() {
    let dir = TempDir::new("install-release");
    let release = dir.path().join("v0.1.0");
    publish(&release, "a build from source", None);
    let fetched = fetch(&release, "");
    assert!(fetched.went_on, "{}", fetched.said);
    assert!(
        fetched.said.contains("made without Weft's release key: SHA256SUMS alone checks"),
        "{}",
        fetched.said
    );
    std::fs::write(release.join(ARCHIVE), "changed on the way").unwrap();
    assert!(!fetch(&release, "").went_on, "the sums still hold");
}

#[test]
fn reads_a_key_whatever_bytes_it_holds() {
    // A key's bytes are written with printf's \x escapes: a zero byte must not end it.
    let dir = TempDir::new("install-release");
    let (weft, public) = key(dir.path(), "weft");
    let release = dir.path().join("v0.1.0");
    publish(&release, "weft's agent and router", Some(&weft));
    let zeros = "00".repeat(32);
    assert!(!fetch(&release, &zeros).went_on);
    assert!(FETCH_RELEASE.contains("302a300506032b6570032100"), "Ed25519's SubjectPublicKeyInfo prefix");
    assert!(fetch(&release, &public).went_on);
}
