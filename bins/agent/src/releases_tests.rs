use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;
use weft_adapter_crypto::{Ed25519Signer, sha256_hex};
use weft_ports::Signer;
use weft_testkit::TempDir;

use super::*;
use crate::release_check::target;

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
    pub(crate) fn publish_signed(&self, version: &str, files: &[(&str, &str)], signer: &dyn Signer) {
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
    let refused = server.releases().take("1.4.0", &server.url()).unwrap_err().to_string();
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
    let refused = server.releases().take("1.4.0", &server.url()).unwrap_err().to_string();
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
    let refused = server.releases().take("1.5.0", &server.url()).unwrap_err().to_string();
    assert!(refused.contains("has no weft-router"), "{refused}");
    assert_eq!(server.current(), Path::new("1.4.0"));
}

#[test]
fn refuses_a_version_that_is_not_a_plain_folder_name() {
    let server = server();
    for version in ["../../etc", ".hidden", "1.4.0/../x", ""] {
        let refused = server.releases().take(version, &server.url()).unwrap_err().to_string();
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
    let elsewhere =
        Releases::new(server.data.path(), Some(server.weft.public_key()), Some(server.published.path()));
    assert!(!elsewhere.updates_itself());
    assert!(elsewhere.take("1.4.0", &server.url()).unwrap_err().to_string().contains("not started from"));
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
    assert_eq!(releases.apply(&Update::GoBack).unwrap_err().to_string(), "there is no release to go back to");
}

#[test]
fn a_release_it_cannot_put_on_trial_never_becomes_the_one_systemd_starts() {
    let server = server();
    server.publish("1.4.0");
    let releases = server.releases();
    // What a full disk or a lost folder does to the note: here, a folder stands at its name.
    std::fs::create_dir_all(server.releases_dir().join(TRIAL).join("in-the-way")).unwrap();
    let refused = releases.take("1.4.0", &server.url()).unwrap_err().to_string();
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

/// What the host of a release may answer while it is down, or for a release it has only half of; and what this server's
/// own disk may say. None of it is of the release, which comes whole the next time.
#[test]
fn a_release_that_did_not_come_whole_is_one_to_ask_for_again() {
    let server = server();
    let release = server.published.path().join("v1.4.0");
    let archive = format!("weft-1.4.0-{}.tar.gz", target());
    let page = "<html>Sorry, this is down for maintenance</html>";
    let sums = format!("{}  {archive}\n{}  SOURCE\n", "a".repeat(64), "b".repeat(64));
    let before = sums.replace("1.4.0", "1.3.0");
    let releases = server.releases();
    for (file, says) in [
        ("SHA256SUMS", None),
        ("SHA256SUMS", Some(page)),
        ("SHA256SUMS", Some("")),
        // Cut short of its last line's end, inside a line, and the list of the release before.
        ("SHA256SUMS", sums.get(..sums.len() - 1)),
        ("SHA256SUMS", sums.get(..70)),
        ("SHA256SUMS", Some(&before)),
        ("SHA256SUMS.sig", None),
        ("SHA256SUMS.sig", Some(page)),
        (archive.as_str(), None),
        (archive.as_str(), Some(page)),
    ] {
        server.publish("1.4.0");
        match says {
            Some(page) => std::fs::write(release.join(file), page).unwrap(),
            None => std::fs::remove_file(release.join(file)).unwrap(),
        }
        let failed = releases.take("1.4.0", &server.url());
        assert!(matches!(failed, Err(NotMoved::ForNow(_))), "{file}, {says:?}: {failed:?}");
    }
    server.publish("1.4.0");
    let in_the_way = server.releases_dir().join(TRIAL);
    std::fs::create_dir_all(in_the_way.join("in-the-way")).unwrap();
    assert!(matches!(releases.take("1.4.0", &server.url()), Err(NotMoved::ForNow(_))));
    std::fs::remove_dir_all(&in_the_way).unwrap();
    assert_eq!(releases.take("1.4.0", &server.url()), Ok(()));
}

#[test]
fn a_release_that_is_not_wefts_or_not_for_this_server_is_one_never_to_ask_for_again() {
    let server = server();
    let whole = [("weft-agent", "agent"), ("weft-router", "router")];
    let refused = || {
        let refused = server.releases().take("1.4.0", &server.url());
        assert!(matches!(refused, Err(NotMoved::ForGood(_))), "{refused:?}");
    };
    server.publish_signed("1.4.0", &whole, &Ed25519Signer::ephemeral());
    refused();
    server.publish_signed("1.4.0", &[("weft-agent", "agent")], &server.weft);
    refused();
    let sums = "it lists no archive for this server\n";
    let release = server.published.path().join("v1.4.0");
    std::fs::write(release.join("SHA256SUMS"), sums).unwrap();
    std::fs::write(release.join("SHA256SUMS.sig"), server.weft.sign(sums.as_bytes())).unwrap();
    refused();
}
