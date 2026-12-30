use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;
use weft_adapter_crypto::{Ed25519Signer, sha256_hex};
use weft_ports::Signer;
use weft_testkit::{TempDir, traced};

use super::*;
use crate::kept_file::tests::unreadable;
use crate::release_check::target;
use crate::release_check::tests::{behind_its_own_certificate, file};

/// A server with release 1.3.0 installed and running, and a folder releases are published to.
pub(crate) struct Server {
    pub(crate) data: TempDir,
    published: TempDir,
    weft: Ed25519Signer,
}

pub(crate) fn server() -> Server {
    let server = Server {
        data: TempDir::new("releases-data"),
        published: TempDir::new("releases-published"),
        weft: Ed25519Signer::ephemeral(),
    };
    let installed = server.releases_dir().join("1.3.0");
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::write(installed.join("weft-agent"), "agent 1.3.0").unwrap();
    std::os::unix::fs::symlink("1.3.0", server.releases_dir().join(CURRENT)).unwrap();
    server
}

impl Server {
    fn releases_dir(&self) -> PathBuf {
        self.data.path().join("releases")
    }

    pub(crate) fn releases(&self) -> Releases {
        let exe = self.releases_dir().join(CURRENT).join("weft-agent");
        Releases::new(self.data.path(), Some(self.weft.public_key()), Some(&exe))
    }

    pub(crate) fn url(&self) -> String {
        format!("file://{}", self.published.path().display())
    }

    /// Publishes `version` holding `files`, its sums signed by `signer`.
    fn publish_signed(&self, version: &str, files: &[(&str, &str)], signer: &dyn Signer) {
        let release = self.published.path().join(format!("v{version}"));
        std::fs::create_dir_all(&release).unwrap();
        let name = format!("weft-{version}-{}.tar.gz", target());
        let archive = archive(files);
        std::fs::write(release.join(&name), &archive).unwrap();
        let sums = format!("{}  {name}\n", sha256_hex(&archive));
        std::fs::write(release.join("SHA256SUMS"), &sums).unwrap();
        std::fs::write(release.join("SHA256SUMS.sig"), signer.sign(sums.as_bytes())).unwrap();
    }

    pub(crate) fn publish(&self, version: &str) {
        self.publish_signed(version, &[("weft-agent", "agent"), ("weft-router", "router")], &self.weft);
    }

    fn current(&self) -> PathBuf {
        std::fs::read_link(self.releases_dir().join(CURRENT)).unwrap()
    }
}

/// A gzipped tar of `files`, each named exactly as given, `..` and all.
pub(crate) fn archive(files: &[(&str, &str)]) -> Vec<u8> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for (name, body) in files {
        let mut header = tar::Header::new_old();
        header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        header.set_size(body.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append(&header, body.as_bytes()).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn takes_a_release_weft_signed_keeping_the_one_before_to_go_back_to() {
    let server = server();
    server.publish("1.4.0");
    let releases = server.releases();
    assert!(releases.updates_itself());
    assert_eq!(
        releases.apply(&Update::Take { version: "1.4.0".into(), releases: server.url() }),
        Ok(Moved::Took("1.4.0".into()))
    );
    assert_eq!(server.current(), Path::new("1.4.0"));
    assert_eq!(std::fs::read_link(server.releases_dir().join(PREVIOUS)).unwrap(), Path::new("1.3.0"));
    let agent = server.releases_dir().join("1.4.0/weft-agent");
    assert_eq!(std::fs::read_to_string(&agent).unwrap(), "agent");
    assert_eq!((mode(&agent), mode(&server.releases_dir().join("1.4.0/weft-router"))), (0o755, 0o755));
    assert_eq!(releases.on_trial().as_deref(), Some("1.4.0"), "on trial until it calls in");
    releases.called_in();
    assert_eq!(releases.on_trial(), None);
}

#[test]
fn refuses_a_release_signed_with_any_key_but_wefts() {
    let server = server();
    server.publish_signed("1.4.0", &[("weft-agent", "a"), ("weft-router", "r")], &Ed25519Signer::ephemeral());
    let refused = server.releases().take("1.4.0", &server.url()).unwrap_err();
    assert!(refused.contains("is not signed with Weft's release key"), "{refused}");
    assert_eq!(server.current(), Path::new("1.3.0"));
    assert!(!server.releases_dir().join("1.4.0").exists(), "nothing of it was unpacked");
}

#[test]
fn refuses_an_archive_changed_after_its_sums_were_signed() {
    let server = server();
    server.publish("1.4.0");
    let name = format!("v1.4.0/weft-1.4.0-{}.tar.gz", target());
    std::fs::write(
        server.published.path().join(name),
        archive(&[("weft-agent", "evil"), ("weft-router", "r")]),
    )
    .unwrap();
    let refused = server.releases().take("1.4.0", &server.url()).unwrap_err();
    assert!(refused.contains("does not match the SHA256SUMS Weft signed"), "{refused}");
    assert_eq!(server.current(), Path::new("1.3.0"));
}

#[test]
fn takes_only_the_agent_and_the_router_and_refuses_a_release_without_both() {
    let server = server();
    let files = [
        ("../../escaped", "x"),
        ("weft-agent", "agent"),
        ("etc/weft/agent.env", "x"),
        ("./weft-router", "r"),
    ];
    server.publish_signed("1.4.0", &files, &server.weft);
    server.releases().take("1.4.0", &server.url()).unwrap();
    let mut unpacked: Vec<_> = std::fs::read_dir(server.releases_dir().join("1.4.0"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    unpacked.sort();
    assert_eq!(unpacked, ["weft-agent", "weft-router"]);
    assert!(!server.data.path().join("escaped").exists() && !server.releases_dir().join("etc").exists());
    server.publish_signed("1.5.0", &[("weft-agent", "agent")], &server.weft);
    let refused = server.releases().take("1.5.0", &server.url()).unwrap_err();
    assert!(refused.contains("has no weft-router"), "{refused}");
    assert_eq!(server.current(), Path::new("1.4.0"));
}

#[test]
fn refuses_a_version_that_is_not_a_plain_folder_name() {
    let server = server();
    for version in ["../../etc", ".hidden", "1.4.0/../x", ""] {
        let refused = server.releases().take(version, &server.url()).unwrap_err();
        assert!(refused.contains("is not a release version"), "{version}: {refused}");
    }
}

#[test]
fn does_not_update_itself_without_wefts_key_or_when_started_from_elsewhere() {
    let server = server();
    server.publish("1.4.0");
    let exe = server.releases_dir().join(CURRENT).join("weft-agent");
    let keyless = Releases::new(server.data.path(), None, Some(&exe));
    assert!(!keyless.updates_itself());
    assert!(keyless.why_not().unwrap_or_default().contains("without Weft's release key"));
    assert!(keyless.why_not().unwrap_or_default().contains("For one Weft made in a cloud account"));
    let elsewhere =
        Releases::new(server.data.path(), Some(server.weft.public_key()), Some(server.published.path()));
    assert!(!elsewhere.updates_itself());
    assert!(elsewhere.take("1.4.0", &server.url()).unwrap_err().contains("not started from"));
    assert_eq!(server.current(), Path::new("1.3.0"));
    assert_eq!(key_named("ab"), None, "a key that is not 32 bytes is no key");
}

#[test]
fn goes_back_to_the_release_before_once_and_says_why_until_a_claim_is_answered() {
    let server = server();
    server.publish("1.4.0");
    let releases = server.releases();
    releases.take("1.4.0", &server.url()).unwrap();
    releases.go_back(Some(("1.4.0", "could not reach\nthe control plane"))).unwrap();
    assert_eq!(server.current(), Path::new("1.3.0"));
    assert_eq!(releases.on_trial(), None);
    let said = releases.went_back().unwrap();
    assert_eq!((said.version.as_str(), said.why.as_str()), ("1.4.0", "could not reach the control plane"));
    assert!(releases.go_back(None).unwrap_err().contains("no release to go back to"), "never forward again");
    releases.called_in();
    assert_eq!(releases.went_back(), None, "said once a claim was answered");
    assert_eq!(releases.apply(&Update::GoBack).unwrap_err(), "there is no release to go back to");
}

#[test]
fn a_release_it_cannot_put_on_trial_never_becomes_the_one_systemd_starts() {
    let server = server();
    server.publish("1.4.0");
    let releases = server.releases();
    // What a full disk or a lost folder does to the note: here, a folder stands at its name.
    std::fs::create_dir_all(server.releases_dir().join(TRIAL).join("in-the-way")).unwrap();
    let refused = releases.take("1.4.0", &server.url()).unwrap_err();
    assert!(refused.contains("cannot take 1.4.0"), "{refused}");
    assert_eq!(server.current(), Path::new("1.3.0"), "untried, nothing would ever take it back");
}

#[test]
fn a_trial_of_a_release_that_never_became_current_is_not_this_ones() {
    let server = server();
    std::fs::write(server.releases_dir().join(TRIAL), "1.4.0\n0\n").unwrap();
    assert_eq!(server.releases().on_trial(), None, "the power went before 1.4.0 became current");
}

#[test]
fn keeps_only_the_release_it_runs_and_the_one_before() {
    let server = server();
    std::fs::create_dir_all(server.releases_dir().join(".1.2.0.partial")).unwrap();
    server.publish("1.4.0");
    server.publish("1.5.0");
    let releases = server.releases();
    releases.take("1.4.0", &server.url()).unwrap();
    releases.take("1.5.0", &server.url()).unwrap();
    let mut kept: Vec<_> = std::fs::read_dir(server.releases_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    kept.sort();
    assert_eq!(
        kept,
        ["1.4.0", "1.5.0", "current", "previous", "trial"],
        "1.3.0 and the unfinished take are gone"
    );
}

#[test]
fn says_when_it_went_back_because_no_claim_was_answered() {
    let server = server();
    server.publish("1.4.0");
    let releases = server.releases();
    for (why, unanswered) in [("it did not start", false), (crate::moving::UNANSWERED, true)] {
        releases.take("1.4.0", &server.url()).unwrap();
        releases.go_back(Some(("1.4.0", why))).unwrap();
        assert_eq!(releases.went_back().map(|said| said.unanswered), Some(unanswered), "{why}");
    }
}

#[test]
fn takes_a_release_behind_a_certificate_that_the_named_roots_hold() {
    let server = server();
    server.publish("1.4.0");
    let (address, own) = behind_its_own_certificate(server.published.path());
    let refused = server.releases().take("1.4.0", &address).unwrap_err();
    assert!(refused.contains("invalid peer certificate"), "{refused}");
    assert_eq!(server.current(), PathBuf::from("1.3.0"));
    let roots = file(&server.data, "roots.pem", &own);
    server.releases().with_roots(Some(roots)).take("1.4.0", &address).unwrap();
    assert_eq!(server.current(), PathBuf::from("1.4.0"));
}

#[test]
fn a_trial_that_cannot_be_read_is_one_of_the_release_that_is_current() {
    let server = server();
    unreadable(&server.releases_dir().join(TRIAL));
    assert_eq!(server.releases().on_trial().as_deref(), Some("1.3.0"));
}

#[test]
fn what_it_went_back_from_is_kept_past_an_answered_claim_until_it_could_be_read_and_said() {
    let server = server();
    let releases = server.releases();
    let note = server.releases_dir().join(WENT_BACK);
    std::fs::write(server.releases_dir().join(TRIAL), "1.3.0\n1\n").unwrap();
    unreadable(&note);

    // It can be read again by the time the claim is answered, which did not say it all the same.
    let (said, events) = traced(|| {
        releases.said_in(|said| {
            std::fs::remove_file(&note).unwrap();
            std::fs::write(&note, "1.4.0\nit did not start\n").unwrap();
            Ok::<_, ()>(said)
        })
    });

    assert_eq!(said, Ok(None));
    let [event] = events.as_slice() else { panic!("one line: {events:?}") };
    assert_eq!(event.level.as_str(), "ERROR");
    assert!(event.fields.get("error").is_some_and(|why| why.contains("symbolic links")), "{event:?}");
    assert_eq!(releases.on_trial(), None, "answered, so the release running is healthy");
    assert_eq!(
        releases.said_in(Err::<(), _>).unwrap_err().map(|said| said.version).as_deref(),
        Some("1.4.0")
    );
    let said = releases.said_in(Ok::<_, ()>).unwrap().map(|said| said.why);
    assert_eq!(said.as_deref(), Some("it did not start"), "said again, as the claim before was not answered");
    assert_eq!(releases.went_back(), None);
}
