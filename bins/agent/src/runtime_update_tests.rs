use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use weft_adapter_crypto::{Ed25519Signer, sha256_hex};
use weft_ports::Signer;
use weft_testkit::TempDir;

use super::*;
use crate::release_check::target;
use crate::release_check::tests::{behind_its_own_certificate, file};
use crate::releases::tests::archive;

/// A server whose runtime service runs release 1.3.0 from its own copy, beside an agent's releases folder, and a
/// folder releases are published to.
struct Server {
    data: TempDir,
    programs: TempDir,
    published: TempDir,
    weft: Ed25519Signer,
}

fn server() -> Server {
    let server = Server {
        data: TempDir::new("runtime-update-data"),
        programs: TempDir::new("runtime-update-programs"),
        published: TempDir::new("runtime-update-published"),
        weft: Ed25519Signer::ephemeral(),
    };
    std::fs::create_dir_all(server.data.path().join("releases")).unwrap();
    let own = server.programs.path().join("1.3.0");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("weft-agent"), "agent 1.3.0").unwrap();
    std::os::unix::fs::symlink("1.3.0", server.programs.path().join(CURRENT)).unwrap();
    server.agent_runs("1.3.0");
    server
}

impl Server {
    fn update(&self) -> RuntimeUpdate {
        let exe = self.programs.path().join("current/weft-agent");
        let releases = Some(format!("file://{}", self.published.path().display()));
        RuntimeUpdate::new(
            self.data.path(),
            self.programs.path(),
            releases,
            Some(self.weft.public_key()),
            Some(&exe),
            "1.3.0",
        )
        .unwrap()
    }

    /// The agent has moved to `version` (its link alone: the service reads nothing else of the agent's).
    fn agent_runs(&self, version: &str) {
        let link = self.data.path().join("releases").join(CURRENT);
        drop(std::fs::remove_file(&link));
        std::os::unix::fs::symlink(version, link).unwrap();
    }

    fn publish(&self, version: &str, signer: &dyn Signer) {
        let release = self.published.path().join(format!("v{version}"));
        std::fs::create_dir_all(&release).unwrap();
        let name = format!("weft-{version}-{}.tar.gz", target());
        let archive = archive(&[("weft-agent", &format!("agent {version}")), ("weft-router", "router")]);
        std::fs::write(release.join(&name), &archive).unwrap();
        let sums = format!("{}  {name}\n", sha256_hex(&archive));
        std::fs::write(release.join("SHA256SUMS"), &sums).unwrap();
        std::fs::write(release.join("SHA256SUMS.sig"), signer.sign(sums.as_bytes())).unwrap();
    }

    fn own(&self) -> PathBuf {
        std::fs::read_link(self.programs.path().join(CURRENT)).unwrap()
    }

    fn copies(&self) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(self.programs.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

#[test]
fn follows_the_agent_to_a_newer_release_which_it_fetches_and_checks_itself() {
    let server = server();
    let update = server.update();
    assert_eq!(update.wanted(), None, "the agent runs its own release");
    server.publish("1.4.0", &server.weft);
    server.agent_runs("1.4.0");
    assert_eq!(update.wanted().as_deref(), Some("1.4.0"));
    update.take("1.4.0").unwrap();
    assert_eq!(server.own(), PathBuf::from("1.4.0"));
    let agent = server.programs.path().join("current/weft-agent");
    assert_eq!(std::fs::read_to_string(&agent).unwrap(), "agent 1.4.0", "the release's own, not the agent's");
    assert_eq!(std::fs::metadata(&agent).unwrap().permissions().mode() & 0o777, 0o755);
    assert!(
        !server.programs.path().join("1.4.0/weft-router").exists(),
        "its copy is the agent's program alone"
    );
    assert_eq!(server.copies(), ["1.4.0", "current"], "no copy of the release before, nothing half-made");
}

#[test]
fn never_goes_back_to_an_older_release() {
    let server = server();
    let update = server.update();
    server.publish("1.2.0", &server.weft);
    server.agent_runs("1.2.0");
    assert_eq!(update.wanted(), None, "the agent went back: the service stays where it is");
    assert!(update.take("1.2.0").is_err());
    assert!(update.take("1.3.0").is_err(), "nor takes its own release again");
    assert_eq!(server.own(), PathBuf::from("1.3.0"));
    assert_eq!(server.copies(), ["1.3.0", "current"]);
}

#[test]
fn refuses_a_release_signed_with_any_key_but_wefts() {
    let server = server();
    let update = server.update();
    server.publish("1.4.0", &Ed25519Signer::ephemeral());
    server.agent_runs("1.4.0");
    let refused = update.take("1.4.0").unwrap_err();
    assert!(refused.contains("not signed with Weft's release key"), "{refused}");
    assert_eq!(server.own(), PathBuf::from("1.3.0"));
    assert_eq!(server.copies(), ["1.3.0", "current"], "nothing of it was written");
}

#[test]
fn reads_nothing_from_the_agents_link_but_a_release_version() {
    let server = server();
    let update = server.update();
    for link in ["../../../etc", "9.9.9/../../x", "", ".9.9.9"] {
        server.agent_runs(if link.is_empty() { "-" } else { link });
        assert_eq!(update.wanted(), None, "{link:?}");
    }
}

#[test]
fn does_not_update_itself_without_wefts_key_or_releases_or_when_started_from_elsewhere() {
    let server = server();
    let exe = server.programs.path().join("current/weft-agent");
    let releases = || Some("https://releases.example".to_owned());
    let key = || Some(server.weft.public_key());
    let made = |releases, key, exe: &std::path::Path| {
        RuntimeUpdate::new(server.data.path(), server.programs.path(), releases, key, Some(exe), "1.3.0")
    };
    assert!(made(releases(), key(), &exe).is_ok());
    assert!(made(releases(), None, &exe).unwrap_err().contains("release key"));
    assert!(made(None, key(), &exe).unwrap_err().contains("WEFT_RELEASES"));
    let elsewhere = server.data.path().join("weft-agent");
    std::fs::write(&elsewhere, "agent").unwrap();
    assert!(made(releases(), key(), &elsewhere).unwrap_err().contains("not started from"));
}

#[test]
fn says_which_release_comes_after_which_by_their_numbers() {
    for (version, than, after) in [
        ("1.4.0", "1.3.0", true),
        ("0.10.0", "0.9.1", true),
        ("2.0.0", "1.99.99", true),
        ("1.3.0", "1.3.0", false),
        ("1.2.9", "1.3.0", false),
        ("1.4.0-rc.1", "1.3.0", false),
        ("1.4.0", "dev", false),
    ] {
        assert_eq!(newer(version, than), after, "{version} after {than}");
    }
}

#[test]
fn takes_a_release_behind_a_certificate_that_the_named_roots_hold() {
    let server = server();
    server.publish("1.4.0", &server.weft);
    let (address, own) = behind_its_own_certificate(server.published.path());
    let mut update = server.update();
    update.releases = address;
    let settings = server.data.path().join("agent.env");
    let update = update.with_roots(None, &settings);
    assert!(update.take("1.4.0").unwrap_err().contains("invalid peer certificate"));
    // Named where the guide says to, once the service runs: its unit gives it no such setting.
    let roots = file(&server.data, "roots.pem", &own);
    std::fs::write(&settings, format!("WEFT_SERVER_ID=srv_a\nSSL_CERT_FILE={}\n", roots.display())).unwrap();
    update.take("1.4.0").unwrap();
    assert_eq!(server.own(), PathBuf::from("1.4.0"));
}

#[test]
fn trusts_the_roots_its_own_setting_names_or_else_the_agents() {
    let server = server();
    let settings = server.data.path().join("agent.env");
    let named = |own: Option<&str>, lines: &str| {
        std::fs::write(&settings, lines).unwrap();
        server.update().with_roots(own.map(PathBuf::from), &settings).roots()
    };
    for (lines, roots) in [
        ("SSL_CERT_FILE=/etc/a.pem\n", Some("/etc/a.pem")),
        // As systemd reads the same line for the agent.
        ("SSL_CERT_FILE=\"/etc/a b.pem\"\n", Some("/etc/a b.pem")),
        ("SSL_CERT_FILE='/etc/a.pem' \n", Some("/etc/a.pem")),
        ("SSL_CERT_FILE=/etc/a.pem\nSSL_CERT_FILE=/etc/b.pem\n", Some("/etc/b.pem")),
        ("SSL_CERT_FILE=/etc/a.pem\nSSL_CERT_FILE=\n", None),
        ("#SSL_CERT_FILE=/etc/a.pem\nMY_SSL_CERT_FILE=/etc/b.pem\n", None),
        ("", None),
    ] {
        assert_eq!(named(None, lines), roots.map(PathBuf::from), "{lines:?}");
    }
    assert_eq!(named(Some("/etc/own.pem"), "SSL_CERT_FILE=/etc/a.pem\n"), Some("/etc/own.pem".into()));
    std::fs::remove_file(&settings).unwrap();
    assert_eq!(server.update().with_roots(None, &settings).roots(), None, "no settings to read");
}
