//! Weft's signature, checked by both scripts a person pipes into a shell (decision 0189): whoever answers for the place
//! a release is fetched from can write sums to match an archive of their own, and self-host.sh runs one as root.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use weft_testkit::TempDir;

use super::{
    INSTALLER, RELEASE_WORKFLOW, SELF_HOST, VERSION, archive, function, in_self_host, release, said, sha256,
};

fn openssl(args: &[&str]) -> Vec<u8> {
    let out = Command::new("openssl").args(args).output().unwrap();
    assert!(out.status.success(), "openssl {args:?}: {}", said(&out));
    out.stdout
}

/// An Ed25519 key made here, and its public half as a release is built with it: raw, in hexadecimal.
fn key(dir: &Path, name: &str) -> (PathBuf, String) {
    let pem = dir.join(format!("{name}.pem"));
    openssl(&["genpkey", "-algorithm", "ed25519", "-out", pem.to_str().unwrap()]);
    let der = openssl(&["pkey", "-in", pem.to_str().unwrap(), "-pubout", "-outform", "DER"]);
    (pem, der[12..].iter().map(|b| format!("{b:02x}")).collect())
}

/// A release of the `weft` command as Weft publishes one, its sums signed with `signer`: where releases are, and it.
fn published(dir: &Path, signer: &Path) -> (PathBuf, PathBuf) {
    let releases = release(dir, |digest| format!("{digest}  {}\n", archive()));
    let folder = releases.join(format!("v{VERSION}"));
    sign(signer, &folder.join("SHA256SUMS"));
    (releases, folder)
}

/// Signs `sums` with `signer`, beside it.
fn sign(signer: &Path, sums: &Path) {
    let (signer, sums) = (signer.to_str().unwrap(), sums.to_str().unwrap());
    openssl(&["pkeyutl", "-sign", "-inkey", signer, "-rawin", "-in", sums, "-out", &format!("{sums}.sig")]);
}

/// A folder to put first on `PATH`, with `program` standing in for the system's.
fn stand_in(dir: &Path, program: &str, script: &str) -> PathBuf {
    let shims = dir.join("shims");
    std::fs::create_dir_all(&shims).unwrap();
    std::fs::write(shims.join(program), format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(shims.join(program), std::fs::Permissions::from_mode(0o755)).unwrap();
    shims
}

/// Another program in the archive's place, with sums written to match: what a mirror, or whoever stands on the way to
/// one, can do without Weft's key.
fn swap_the_archive_and_its_sums(dir: &Path, folder: &Path) {
    let stage = dir.join("theirs");
    std::fs::create_dir_all(&stage).unwrap();
    std::fs::write(stage.join("weft"), "#!/bin/sh\necho theirs\n").unwrap();
    std::fs::set_permissions(stage.join("weft"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let packed = folder.join(archive());
    let made = Command::new("tar").arg("-czf").arg(&packed).arg("-C").arg(&stage).arg("weft").status();
    assert!(made.unwrap().success());
    std::fs::write(folder.join("SHA256SUMS"), format!("{}  {}\n", sha256(&packed), archive())).unwrap();
}

/// `install.sh` as the release publishes it: the version and Weft's key written in by the Release workflow's own line.
fn published_script(dir: &Path, key: &str) -> PathBuf {
    let fill = RELEASE_WORKFLOW.lines().map(str::trim).find(|line| line.starts_with("fill=")).unwrap();
    let filled = Command::new("bash")
        .env("LC_ALL", "C")
        .args(["-ec", &format!("{fill}\nsed \"$fill\" \"$0\""), INSTALLER])
        .env("VERSION", VERSION)
        .env("WEFT_RELEASE_PUBLIC_KEY", key)
        .output()
        .unwrap();
    assert!(filled.status.success(), "{}", said(&filled));
    let path = dir.join("install.sh");
    std::fs::write(&path, filled.stdout).unwrap();
    path
}

/// Runs `script` as a person does who sets nothing but where releases are, with `path` before the rest of `PATH`.
fn run(script: &Path, dir: &Path, releases: &Path, path: &Path) -> Output {
    Command::new("sh")
        .arg(script)
        .env("WEFT_RELEASES_URL", format!("file://{}", releases.display()))
        .env("WEFT_INSTALL_DIR", dir.join("bin"))
        .env("PATH", format!("{}:{}", path.display(), std::env::var("PATH").unwrap()))
        .env_remove("WEFT_VERSION")
        .env_remove("WEFT_RELEASE_PUBLIC_KEY")
        .output()
        .unwrap()
}

#[test]
fn install_sh_takes_a_release_weft_signed_and_none_whose_sums_were_rewritten() {
    let dir = TempDir::new("cli-signed");
    let (weft, public) = key(dir.path(), "weft");
    let (releases, folder) = published(dir.path(), &weft);
    let script = published_script(dir.path(), &public);
    let installed = dir.path().join("bin/weft");
    let out = run(&script, dir.path(), &releases, dir.path());
    assert!(out.status.success(), "{}", said(&out));
    assert!(
        !said(&out).contains("SHA256SUMS"),
        "nothing to say of a release that checks out: {}",
        said(&out)
    );
    std::fs::remove_file(&installed).unwrap();

    swap_the_archive_and_its_sums(dir.path(), &folder);
    let out = run(&script, dir.path(), &releases, dir.path());
    assert!(!out.status.success() && !installed.exists(), "it installed their program: {}", said(&out));
    assert!(
        said(&out).contains("is not signed with Weft's release key: nothing was installed"),
        "{}",
        said(&out)
    );

    std::fs::remove_file(folder.join("SHA256SUMS.sig")).unwrap();
    let out = run(&script, dir.path(), &releases, dir.path());
    assert!(!out.status.success() && !installed.exists(), "{}", said(&out));
    assert!(said(&out).contains("has no SHA256SUMS.sig"), "{}", said(&out));
}

/// macOS's own openssl is LibreSSL, which cannot check the signature, and a small container has none: the command still
/// installs there, by its sums, and says what was not checked.
#[test]
fn install_sh_says_when_no_openssl_here_can_check_the_signature() {
    let dir = TempDir::new("cli-libressl");
    let (weft, public) = key(dir.path(), "weft");
    let (releases, _) = published(dir.path(), &weft);
    let shims = stand_in(dir.path(), "openssl", "echo \"unknown option '-rawin'\" >&2\nexit 1");
    let out = run(&published_script(dir.path(), &public), dir.path(), &releases, &shims);
    assert!(out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("no openssl here can check Weft's signature"), "{}", said(&out));
}

/// A Mac's build is added once its release is out, with sums of its own, so that the ones every agent reads are never
/// replaced (decision 0216); a release from before that, or somebody's own, lists it in `SHA256SUMS`.
#[test]
fn install_sh_checks_a_macs_build_against_sums_of_its_own() {
    let dir = TempDir::new("cli-mac");
    let (weft, public) = key(dir.path(), "weft");
    let (releases, folder) = published(dir.path(), &weft);
    let mac = stand_in(dir.path(), "uname", "if [ \"$1\" = -m ]; then echo arm64; else echo Darwin; fi");
    let script = published_script(dir.path(), &public);
    let install = || {
        let out = run(&script, dir.path(), &releases, &mac);
        let installed = std::fs::remove_file(dir.path().join("bin/weft")).is_ok();
        assert_eq!(out.status.success(), installed, "{}", said(&out));
        (installed, said(&out))
    };
    let (installed, before) = install();
    assert!(!installed && before.contains("the Mac build follows a new release by a while"), "{before}");

    let build = format!("weft-cli-{VERSION}-aarch64-apple-darwin.tar.gz");
    std::fs::copy(folder.join(archive()), folder.join(&build)).unwrap();
    let line = format!("{}  {build}\n", sha256(&folder.join(&build)));
    let (installed, unlisted) = install();
    assert!(!installed && unlisted.contains("SHA256SUMS does not list"), "{unlisted}");

    let own = folder.join("SHA256SUMS.macos");
    std::fs::write(&own, &line).unwrap();
    sign(&weft, &own);
    let (installed, out) = install();
    assert!(installed, "{out}");
    let (other, _) = key(dir.path(), "other");
    sign(&other, &own);
    let (installed, out) = install();
    assert!(!installed && out.contains("SHA256SUMS.macos is not signed with Weft's release key"), "{out}");

    std::fs::remove_file(&own).unwrap();
    std::fs::write(folder.join("SHA256SUMS"), &line).unwrap();
    sign(&weft, &folder.join("SHA256SUMS"));
    let (installed, out) = install();
    assert!(installed, "{out}");
}

/// The release writes its version and its key into both scripts. One published with the first alone could check nothing
/// it downloads, and says so rather than going on; a copy from the repository, with neither, still installs the release
/// it is told to (`installs_weft_from_a_release_once_it_matches_its_checksum`).
#[test]
fn a_published_script_that_lost_its_key_installs_nothing() {
    let dir = TempDir::new("cli-lost-key");
    let (weft, public) = key(dir.path(), "weft");
    let (releases, _) = published(dir.path(), &weft);
    for lost in ["@WEFT_RELEASE_PUBLIC_KEY@", "", "not a key"] {
        let out = run(&published_script(dir.path(), lost), dir.path(), &releases, dir.path());
        assert!(!out.status.success() && !dir.path().join("bin/weft").exists(), "{lost:?}: {}", said(&out));
        assert!(said(&out).contains("release key"), "{lost:?}: {}", said(&out));
    }
    let given = Command::new("sh")
        .arg(published_script(dir.path(), ""))
        .env("WEFT_RELEASES_URL", format!("file://{}", releases.display()))
        .env("WEFT_INSTALL_DIR", dir.path().join("bin"))
        .env("WEFT_RELEASE_PUBLIC_KEY", public)
        .output()
        .unwrap();
    assert!(given.status.success(), "a key of their own, for builds of their own: {}", said(&given));
}

/// Self-host checks its release as a server's install does, word for word, so what `install_release_tests.rs` holds of
/// that function holds here, and before any of the archive is unpacked; and it finds its key as `install.sh` does.
#[test]
fn self_host_checks_weft_s_signature_as_a_servers_install_does() {
    let script = std::fs::read_to_string(SELF_HOST).unwrap();
    let server = weft_domain::ServerId::parse("srv_abc").unwrap();
    let install = weft_application::install_script(&weft_application::InstallSettings {
        server: &server,
        control_plane: "https://cp.example.com/",
        agent_token: "a-token-of-at-least-thirty-two-chars",
        releases: "https://github.com/weftsh/weft/releases/download",
        version: "0.1.0",
        release_key: None,
        locked_down: false,
    })
    .unwrap();
    assert_eq!(function(&script, "fetch_release"), function(&install, "fetch_release"));
    let installer = std::fs::read_to_string(INSTALLER).unwrap();
    assert_eq!(function(&script, "release_key"), function(&installer, "release_key"));
    // A line of its own, so that a script without a key stops, before it has changed anything on the server.
    in_self_host(function(&script, "check_server"), "\n  signed_with=\"$(release_key)\"\n");
    let release = function(&script, "install_release");
    let checked = in_self_host(
        release,
        "\n  fetch_release \"$releases/v$version\" \"$file\" \"$tmp\" \"$signed_with\"\n",
    );
    assert!(checked < in_self_host(release, "tar -xzf"), "checked before it is unpacked");
    assert!(checked < in_self_host(release, "install -m 0755"), "checked before it is installed");
    let installing = function(&script, "self_host");
    assert!(
        in_self_host(installing, "archive_packages ca-certificates curl iproute2 openssl\n")
            < in_self_host(installing, "  install_release \"$releases\"\n"),
        "openssl is in place first"
    );
}

#[path = "install_mac_tests.rs"]
mod install_mac_tests;
