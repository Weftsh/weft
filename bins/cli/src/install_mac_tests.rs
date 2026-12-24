//! The published `install.sh` on a Mac while the newest release has no Mac build yet: `publish` puts the Linux files up
//! and the release is `latest`, and the Mac build is added minutes or hours later (decision 0216). It takes the release
//! before that the script names, checked as any other, and for no other reason than a build that is not there.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use weft_testkit::TempDir;

use super::super::{INSTALLER, RELEASE_WORKFLOW, VERSION, said, sha256};
use super::{key, sign, stand_in};

const OLDER: &str = "9.9.8";
const APPLE_SILICON: &str = "if [ \"$1\" = -m ]; then echo arm64; else echo Darwin; fi";

fn build(version: &str) -> String {
    format!("weft-cli-{version}-aarch64-apple-darwin.tar.gz")
}

/// Two releases, signed: 9.9.9 as `publish` leaves it, with Linux files alone, and 9.9.8 with its Mac files.
struct Releases {
    dir: TempDir,
    signer: PathBuf,
    public: String,
}

impl Releases {
    fn new(name: &str) -> Self {
        let dir = TempDir::new(name);
        let (signer, public) = key(dir.path(), "weft");
        let releases = Self { dir, signer, public };
        std::fs::create_dir_all(releases.folder(VERSION)).unwrap();
        let sums = releases.folder(VERSION).join("SHA256SUMS");
        std::fs::write(&sums, format!("{}  a-linux-build.tar.gz\n", "0".repeat(64))).unwrap();
        sign(&releases.signer, &sums);
        releases.add_the_mac_build(OLDER);
        releases
    }

    fn folder(&self, version: &str) -> PathBuf {
        self.dir.path().join(format!("releases/v{version}"))
    }

    /// What `publish-macos` adds: a `weft` that says its version, and sums of its own.
    fn add_the_mac_build(&self, version: &str) {
        let (folder, stage) = (self.folder(version), self.dir.path().join("stage"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&stage).unwrap();
        std::fs::write(stage.join("weft"), format!("#!/bin/sh\necho \"weft {version}\"\n")).unwrap();
        std::fs::set_permissions(stage.join("weft"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let packed = folder.join(build(version));
        let made = Command::new("tar").arg("-czf").arg(&packed).arg("-C").arg(&stage).arg("weft").status();
        assert!(made.unwrap().success());
        let sums = folder.join("SHA256SUMS.macos");
        std::fs::write(&sums, format!("{}  {}\n", sha256(&packed), build(version))).unwrap();
        sign(&self.signer, &sums);
    }

    /// `install.sh` as the `pack` job writes it, by the job's own lines, naming `before` as the release before.
    fn script(&self, before: &str) -> PathBuf {
        let made = RELEASE_WORKFLOW
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("fill=") || line.ends_with("install/cli.sh > dist/install.sh"))
            .collect::<Vec<_>>();
        assert_eq!(made.len(), 2, "{made:?}");
        for folder in ["install", "dist"] {
            std::fs::create_dir_all(self.dir.path().join(folder)).unwrap();
        }
        std::fs::copy(INSTALLER, self.dir.path().join("install/cli.sh")).unwrap();
        let out = Command::new("bash")
            .env("LC_ALL", "C")
            .args(["-euc", &made.join("\n")])
            .current_dir(self.dir.path())
            .env("VERSION", VERSION)
            .env("WEFT_RELEASE_PUBLIC_KEY", &self.public)
            .env("MAC_BEFORE", before)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", said(&out));
        self.dir.path().join("dist/install.sh")
    }

    /// Runs `script` where `uname` answers as `system` does, with releases at `url`: whether it installed, and what it
    /// said.
    fn install(&self, script: &Path, system: &str, url: &str, version: Option<&str>) -> (bool, String) {
        let shims = stand_in(self.dir.path(), "uname", system);
        let mut command = Command::new("sh");
        command
            .arg(script)
            .env("WEFT_RELEASES_URL", url)
            .env("WEFT_INSTALL_DIR", self.dir.path().join("bin"))
            .env("PATH", format!("{}:{}", shims.display(), std::env::var("PATH").unwrap()))
            .env("NO_PROXY", "127.0.0.1")
            .env("no_proxy", "127.0.0.1")
            .env_remove("WEFT_VERSION")
            .env_remove("WEFT_RELEASE_PUBLIC_KEY");
        if let Some(version) = version {
            command.env("WEFT_VERSION", version);
        }
        let out = command.output().unwrap();
        let installed = std::fs::remove_file(self.dir.path().join("bin/weft")).is_ok();
        assert_eq!(out.status.success(), installed, "{}", said(&out));
        (installed, said(&out))
    }

    fn url(&self) -> String {
        format!("file://{}/releases", self.dir.path().display())
    }

    /// The documented command on an Apple Silicon Mac.
    fn documented(&self) -> (bool, String) {
        self.install(&self.script(OLDER), APPLE_SILICON, &self.url(), None)
    }
}

#[test]
fn a_mac_gets_the_release_before_while_the_newest_has_no_mac_build() {
    let releases = Releases::new("mac-before");
    let (installed, said) = releases.documented();
    assert!(installed, "{said}");
    assert!(said.contains("weft 9.9.9 has no Mac build yet"), "{said}");
    assert!(said.contains("run the same command later to get 9.9.9"), "{said}");
    assert!(said.contains(&format!("Installed weft {OLDER} as ")), "{said}");
    assert!(!said.contains("curl:"), "nothing went wrong, so nothing says so: {said}");

    releases.add_the_mac_build(VERSION);
    let (installed, said) = releases.documented();
    assert!(installed && said.contains("Installed weft 9.9.9 as ") && !said.contains(OLDER), "{said}");
}

#[test]
fn the_release_before_is_checked_as_any_other() {
    let releases = Releases::new("mac-before-checked");
    let sums = releases.folder(OLDER).join("SHA256SUMS.macos");
    let refused = |why: &str| {
        let (installed, said) = releases.documented();
        assert!(!installed && said.contains(why) && said.contains("nothing was installed"), "{why}: {said}");
    };
    let (other, _) = key(releases.dir.path(), "other");
    sign(&other, &sums);
    refused("SHA256SUMS.macos is not signed with Weft's release key");
    std::fs::remove_file(releases.folder(OLDER).join("SHA256SUMS.macos.sig")).unwrap();
    refused("has no SHA256SUMS.macos.sig");
    std::fs::write(&sums, format!("{}  {}\n", "0".repeat(64), build(OLDER))).unwrap();
    sign(&releases.signer, &sums);
    refused("does not match its SHA256SUMS.macos");
}

#[test]
fn says_both_versions_when_neither_has_a_mac_build() {
    let releases = Releases::new("mac-neither");
    std::fs::remove_file(releases.folder(OLDER).join(build(OLDER))).unwrap();
    let (installed, said) = releases.documented();
    let last = said.lines().last().unwrap();
    assert!(
        !installed && ["9.9.9", OLDER, "WEFT_VERSION"].iter().all(|named| last.contains(named)),
        "{said}"
    );
}

/// Whoever named a release gets that one or none; a Mac build is missing on a Mac alone; and a script that names no
/// release before has none to take.
#[test]
fn takes_no_other_release_than_the_one_that_was_asked_for() {
    let releases = Releases::new("mac-no-other");
    let (script, url) = (releases.script(OLDER), releases.url());
    let intel = APPLE_SILICON.replace("arm64", "x86_64");
    let linux = APPLE_SILICON.replace("Darwin", "Linux");
    for (system, version, why) in [
        (APPLE_SILICON, Some(VERSION), "the Mac build follows a new release by a while"),
        (&linux, None, "no weft-cli-9.9.9-aarch64-unknown-linux-musl.tar.gz in"),
        (&intel, None, "not Intel Macs"),
    ] {
        let (installed, said) = releases.install(&script, system, &url, version);
        assert!(!installed && said.contains(why) && !said.contains(OLDER), "{system} {version:?}: {said}");
    }
    for none in ["", "@WEFT_VERSION_BEFORE@"] {
        let (installed, said) = releases.install(&releases.script(none), APPLE_SILICON, &url, None);
        assert!(!installed && said.contains("the Mac build follows a new release by a while"), "{said}");
    }
    let copy = Path::new(INSTALLER);
    let (installed, said) = releases.install(copy, APPLE_SILICON, &url, Some(VERSION));
    assert!(!installed && said.contains("the Mac build follows a new release by a while"), "{said}");
}

#[test]
fn a_build_that_is_there_and_does_not_fit_is_refused_and_not_passed_over() {
    let releases = Releases::new("mac-does-not-fit");
    releases.add_the_mac_build(VERSION);
    let sums = releases.folder(VERSION).join("SHA256SUMS.macos");
    let refused = |why: &str| {
        let (installed, said) = releases.documented();
        assert!(!installed && said.contains(why) && !said.contains(OLDER), "{why}: {said}");
    };
    let (other, _) = key(releases.dir.path(), "other");
    sign(&other, &sums);
    refused("is not signed with Weft's release key");
    std::fs::write(&sums, format!("{}  {}\n", "0".repeat(64), build(VERSION))).unwrap();
    sign(&releases.signer, &sums);
    refused("does not match its SHA256SUMS.macos");
    std::fs::remove_file(&sums).unwrap();
    refused("SHA256SUMS does not list");
}

/// Serves `releases` over HTTP until the test ends, and answers `missing` for a file that is not there: where it does.
fn serve(releases: PathBuf, missing: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
            let asked: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
            let path = asked[0].split(' ').nth(1).unwrap().trim_start_matches('/').to_owned();
            let (status, body) =
                std::fs::read(releases.join(path)).map_or((missing, Vec::new()), |body| ("200 OK", body));
            let head =
                format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            stream.write_all(&[head.into_bytes(), body].concat()).unwrap();
        }
    });
    url
}

#[test]
fn only_a_file_that_is_not_there_counts_as_a_build_that_is_not_out() {
    let releases = Releases::new("mac-over-http");
    let script = releases.script(OLDER);
    let at = |url: &str| releases.install(&script, APPLE_SILICON, url, None);
    let served = releases.dir.path().join("releases");

    let (installed, said) = at(&serve(served.clone(), "404 Not Found"));
    assert!(installed && said.contains(&format!("Installed weft {OLDER} as ")), "{said}");

    let (installed, said) = at(&serve(served, "500 Internal Server Error"));
    assert!(!installed && said.contains("error: 500") && !said.contains(OLDER), "{said}");

    let closed = weft_testkit::closed_port();
    let (installed, said) = at(&format!("http://{}", closed.address()));
    assert!(!installed && said.contains("curl: (7)") && !said.contains(OLDER), "{said}");
}
