//! A real agent taking a release (decision 0069): the scenario's control plane names it, a folder publishes it as the
//! release workflow does (an archive per kind of server, `SHA256SUMS` and its signature), signed with the key the
//! scenario's agent knows as Weft's or with another, and the agent's own loop claims, is told to take it, and takes
//! it or refuses it and says why at its next claim.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cucumber::{given, then, when};
use flate2::Compression;
use flate2::write::GzEncoder;
use weft_adapter_crypto::{Ed25519Signer, sha256_hex};
use weft_agent::Releases;
use weft_ports::Signer;
use weft_testkit::TempDir;

use super::builds::connect;
use crate::world::Weft;

/// Where the scenario's releases are published, and the key its agents take for Weft's.
#[derive(Debug)]
pub(crate) struct Published {
    folder: TempDir,
    weft: Ed25519Signer,
}

impl Published {
    pub(crate) fn new() -> Self {
        Self { folder: TempDir::new("features-releases"), weft: Ed25519Signer::ephemeral() }
    }

    /// What the control plane hands servers as `WEFT_RELEASES_URL`.
    pub(crate) fn url(&self) -> String {
        format!("file://{}", self.folder.path().display())
    }

    /// A server's releases under `data`, as the install script leaves them: the agent running now unpacked in its own
    /// version's folder and started from `current`, checked against the scenario's key.
    pub(crate) fn installed(&self, data: &Path) -> Releases {
        let releases = data.join("releases");
        let running = releases.join(weft_contracts::VERSION);
        std::fs::create_dir_all(&running).unwrap();
        std::fs::write(running.join("weft-agent"), "the agent running now").unwrap();
        std::os::unix::fs::symlink(weft_contracts::VERSION, releases.join("current")).unwrap();
        Releases::new(data, Some(self.weft.public_key()), Some(&releases.join("current/weft-agent")))
    }

    /// Publishes `version`, its sums signed by `signer`.
    fn publish(&self, version: &str, signer: &dyn Signer) {
        let release = self.folder.path().join(format!("v{version}"));
        std::fs::create_dir_all(&release).unwrap();
        // The archive for this kind of server, named as the release workflow names it.
        let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
        let name = format!("weft-{version}-{arch}-unknown-linux-musl.tar.gz");
        let archive = archive(&[("weft-agent", &format!("agent {version}")), ("weft-router", "router")]);
        std::fs::write(release.join(&name), &archive).unwrap();
        let sums = format!("{}  {name}\n", sha256_hex(&archive));
        std::fs::write(release.join("SHA256SUMS"), &sums).unwrap();
        std::fs::write(release.join("SHA256SUMS.sig"), signer.sign(sums.as_bytes())).unwrap();
    }
}

/// A gzipped tar of `files`.
fn archive(files: &[(&str, &str)]) -> Vec<u8> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for (name, body) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(body.len() as u64);
        header.set_mode(0o755);
        tar.append_data(&mut header, name, body.as_bytes()).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

#[given(regex = r#"^release "(.+)" is published, signed with (Weft's key|a key that is not Weft's)$"#)]
fn release_published(world: &mut Weft, version: String, key: String) {
    let published = world.published.as_ref().expect("the control plane names no release");
    if key == "Weft's key" {
        published.publish(&version, &published.weft);
    } else {
        published.publish(&version, &Ed25519Signer::ephemeral());
    }
}

#[when("a server that updates itself connects")]
async fn a_server_that_updates_itself_connects(world: &mut Weft) {
    connect(world).await;
    super::held::run(world);
}

#[then(expr = "within {int} seconds it has taken release {string} and stopped for it to start")]
async fn took_and_stopped(world: &mut Weft, seconds: u64, version: String) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !world.running.as_ref().expect("no server is running").stopped() {
        assert!(Instant::now() < deadline, "the server never stopped for the release to start");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let releases = releases(world);
    assert_eq!(std::fs::read_link(releases.join("current")).unwrap(), Path::new(&version));
    let agent = std::fs::read_to_string(releases.join(&version).join("weft-agent")).unwrap();
    assert_eq!(agent, format!("agent {version}"), "the agent it took is the one Weft published");
    let trial = std::fs::read_to_string(releases.join("trial")).unwrap();
    assert!(trial.starts_with(&format!("{version}\n")), "on trial until it calls in: {trial}");
}

#[then("it keeps the release it ran before, to go back to")]
fn keeps_the_one_before(world: &mut Weft) {
    let previous = std::fs::read_link(releases(world).join("previous")).unwrap();
    assert_eq!(previous, Path::new(weft_contracts::VERSION));
}

#[then(regex = r#"^within (\d+) seconds `weft agents rollout` says it halted because a server "(.+)"$"#)]
async fn within_seconds_halted(world: &mut Weft, seconds: u64, why: String) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !super::agent_updates::rollout(world).await.halted {
        assert!(Instant::now() < deadline, "the rollout never halted");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    super::agent_updates::rollout_halted_because(world, why).await;
}

#[then("the server still runs the release it ran before, and keeps working")]
fn still_runs_the_one_before(world: &mut Weft) {
    let releases = releases(world);
    assert_eq!(std::fs::read_link(releases.join("current")).unwrap(), Path::new(weft_contracts::VERSION));
    let mut kept: Vec<_> = std::fs::read_dir(&releases).unwrap().map(|e| e.unwrap().file_name()).collect();
    // What it went back from stays until the claim that said so is answered, which a held claim may not be yet.
    kept.retain(|name| name != "went-back");
    kept.sort();
    assert_eq!(kept, [weft_contracts::VERSION, "current"], "nothing of the refused release was kept");
    assert!(!world.running.as_ref().expect("no server is running").stopped(), "it did not stop");
}

fn releases(world: &Weft) -> PathBuf {
    world.agent_data.as_ref().expect("no server is connected").path().join("releases")
}
