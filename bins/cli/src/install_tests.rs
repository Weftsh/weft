//! `install/cli.sh`, the script that installs this command (decision 0060), run against a release laid out in a
//! folder as GitHub lays one out: it installs a build that matches the release's SHA256SUMS and nothing else.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use weft_testkit::TempDir;

const INSTALLER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../install/cli.sh");
const SELF_HOST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../install/self-host.sh");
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
    for target in ["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl", "aarch64-apple-darwin"] {
        assert!(RELEASE_WORKFLOW.contains(target), "the release does not build {target}");
    }
    // Intel Mac CLI builds were dropped so macos-latest queue time cannot block Linux agent releases
    // (decision 0216; run 50930661479). A `! grep … x86_64-apple-darwin` guard may mention the name.
    assert!(
        !RELEASE_WORKFLOW.lines().any(|line| {
            let trimmed = line.trim();
            !trimmed.starts_with('#')
                && !trimmed.contains("! grep")
                && !trimmed.contains("'! grep")
                && !trimmed.contains("\"! grep")
                && trimmed.contains("x86_64-apple-darwin")
        }),
        "the release must not build x86_64-apple-darwin"
    );
    for made in [
        "weft-cli-$VERSION-$target.tar.gz",
        "weft-control-plane-$VERSION-$target.tar.gz\" \"$bins\" weft-control-plane weft dashboard",
        "SHA256SUMS",
        "install/cli.sh",
        "install/self-host.sh",
        "@WEFT_VERSION@",
        "build-linux",
        "build-macos",
        "publish-macos",
        "needs: [build-linux, dashboard]",
    ] {
        assert!(RELEASE_WORKFLOW.contains(made), "the release does not make {made}");
    }
    assert!(
        !RELEASE_WORKFLOW.contains("needs: [build-linux, build-macos"),
        "publish must not wait on build-macos"
    );
}

/// Where `needle` first appears in the self-host script, failing if it does not.
fn in_self_host(script: &str, needle: &str) -> usize {
    script.find(needle).unwrap_or_else(|| panic!("self-host.sh has no {needle:?}"))
}

#[test]
fn self_host_is_read_whole_before_any_of_it_runs() {
    let script = std::fs::read_to_string(SELF_HOST).unwrap();
    let checked = Command::new("bash").arg("-n").arg(SELF_HOST).output().unwrap();
    assert!(checked.status.success(), "{}", said(&checked));
    // Piped into bash, the last thing it reads is one command, read whole before any of it runs.
    let last = &script[in_self_host(&script, "\ncase \"${1:-}\" in\n")..];
    assert!(last.ends_with("\nesac\n"), "{last}");
    for command in ["'') self_host </dev/null ;;", "rotate-secret-key) rotate_secret_key </dev/null ;;"] {
        assert!(last.contains(command), "nothing it runs reads the rest of it: {command}");
    }
    assert!(script.contains("set -euo pipefail\n"));
}

#[test]
fn self_host_checks_the_release_before_installing_any_of_it() {
    let script = std::fs::read_to_string(SELF_HOST).unwrap();
    let release = &script[in_self_host(&script, "install_release() {")..];
    let checked = in_self_host(release, "check_download \"$tmp\" \"$file\"");
    assert!(checked < in_self_host(release, "tar -xzf"), "checked before it is unpacked");
    assert!(checked < in_self_host(release, "install -m 0755"), "checked before it is installed");
    assert!(script.contains("[ \"$actual\" = \"$expected\" ] || fail"), "a mismatch is refused");
    assert!(script.contains("[ -n \"$expected\" ] || fail"), "so is a file the sums do not list");
}

#[test]
fn self_host_keeps_its_secrets_off_command_lines_and_out_of_other_hands() {
    let script = std::fs::read_to_string(SELF_HOST).unwrap();
    let settings = &script[in_self_host(&script, "write_settings() {")..];
    assert!(
        in_self_host(settings, "umask 077") < in_self_host(settings, "echo \"WEFT_TOKEN=$token\""),
        "readable by root alone from the moment it is written"
    );
    for line in script.lines().filter(|l| l.contains("$token") || l.contains("$password")) {
        let line = line.trim();
        let kept = line.starts_with("echo \"WEFT_TOKEN=")
            || line.starts_with("printf '%s\\n' \"$token\" > /etc/weft/token")
            || line.starts_with("WEFT_API_URL=\"$api\" WEFT_TOKEN=\"$token\" weft ")
            || line.starts_with("ALTER ROLE weft LOGIN PASSWORD")
            || line.starts_with("echo \"postgres://weft:$password@")
            || line.starts_with("token=\"${token:-")
            || line.starts_with("if [ -z \"$token\" ] ||");
        assert!(kept, "a secret where `ps` or a log could see it: {line}");
    }
    assert!(script.contains("od -An -N32 -tx1 /dev/urandom"), "secrets from the kernel's randomness");
}

/// A server removed from its team keeps its record, as "removed", but Weft forgot its key (decision 0063): run
/// again on it, self-host connects it afresh rather than asking for an install script Weft can no longer make.
#[test]
fn self_host_connects_its_server_afresh_once_it_was_removed() {
    let script = std::fs::read_to_string(SELF_HOST).unwrap();
    let connecting = &script[in_self_host(&script, "install_this_server() {")..];
    let connecting = &connecting[..in_self_host(connecting, "cli servers connect")];
    assert!(connecting.contains("\\\"status\\\":\\\"removed\\\""), "{connecting}");
}

/// What self-host's own check says of a system: its `system_problem`, run on `os_release` and `systemd`.
fn self_host_says_of(os_release: &str, systemd: &str) -> String {
    let script = std::fs::read_to_string(SELF_HOST).unwrap();
    let start = in_self_host(&script, "system_problem() {");
    let function = &script[start..start + in_self_host(&script[start..], "\n}\n") + 3];
    let dir = TempDir::new("self-host-system");
    let file = dir.path().join("os-release");
    std::fs::write(&file, os_release).unwrap();
    let out = Command::new("bash")
        .args(["-euo", "pipefail", "-c"])
        .arg(format!("{function}system_problem \"$1\" \"$2\""))
        .arg("check")
        .arg(&file)
        .arg(systemd)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", said(&out));
    String::from_utf8(out.stdout).unwrap()
}

/// Self-host refuses what `weft servers install` refuses over SSH (decision 0091), in the same words, before it
/// installs anything.
#[test]
fn self_host_refuses_an_older_system_as_the_check_over_ssh_does() {
    let noble = "PRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nNAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nID=ubuntu\n";
    let systems = [
        (noble, 255),
        ("PRETTY_NAME=\"Ubuntu 26.04 LTS\"\nVERSION_ID=\"26.04\"\nID=ubuntu\n", 258),
        ("PRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\nVERSION_ID=\"13\"\nID=debian\n", 257),
        ("PRETTY_NAME=\"Ubuntu 22.04.5 LTS\"\nVERSION_ID=\"22.04\"\nID=ubuntu\n", 249),
        ("PRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"\nVERSION_ID=\"12\"\nID=debian\n", 252),
        ("PRETTY_NAME=\"Ubuntu 23.10\"\nVERSION_ID=\"23.10\"\nID=ubuntu\n", 254),
        ("PRETTY_NAME=\"CentOS Linux 7 (Core)\"\nVERSION_ID=\"7\"\nID=\"centos\"\n", 219),
        (noble, 252),
        ("", 255),
    ];
    for (os_release, systemd) in systems {
        let facts = weft_domain::ServerFacts {
            machine: "x86_64".to_owned(),
            os_release: os_release.to_owned(),
            systemd: true,
            systemd_version: Some(systemd),
            root: weft_domain::RootAccess::Root,
            memory_kib: Some(4_000_000),
        };
        let over_ssh = weft_domain::check_server(&facts).err().unwrap_or_default();
        let line = format!("systemd {systemd} ({systemd}.4-1)");
        let said: Vec<String> = self_host_says_of(os_release, &line).lines().map(str::to_owned).collect();
        assert_eq!(said, over_ssh, "{os_release}");
    }
    assert!(
        self_host_says_of(noble, "").is_empty(),
        "a systemd that says no version is judged by its system"
    );
    let script = std::fs::read_to_string(SELF_HOST).unwrap();
    in_self_host(function(&script, "check_server"), "problems=\"$(system_problem /etc/os-release");
    let installing = function(&script, "self_host");
    assert!(
        in_self_host(installing, "  check_server\n") < in_self_host(installing, "  archive_indexes\n"),
        "checked before anything is installed"
    );
}

/// The text of the shell function `name` in `script`, from its first line to its closing brace.
fn function<'a>(script: &'a str, name: &str) -> &'a str {
    let start =
        script.find(&format!("{name}() {{")).unwrap_or_else(|| panic!("the script has no function {name}"));
    let length = script[start..].find("\n}\n").unwrap_or_else(|| panic!("{name} never closes"));
    &script[start..start + length + 3]
}

/// Self-host fetches the archive's indexes and installs its packages as a server's install does, trying again while a
/// mirror is part way through a sync and waiting for another apt run's lock, word for word: what the install's own
/// tests hold of `archive_indexes` and `archive_packages` holds here too.
#[test]
fn self_host_fetches_the_archives_indexes_and_installs_as_a_servers_install_does() {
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
    let script = std::fs::read_to_string(SELF_HOST).unwrap();
    assert_eq!(function(&script, "archive_indexes"), function(&install, "archive_indexes"));
    assert_eq!(function(&script, "archive_packages"), function(&install, "archive_packages"));
    let installing = function(&script, "self_host");
    assert!(
        in_self_host(installing, "  archive_indexes\n") < in_self_host(installing, "  archive_packages ")
    );
    assert_eq!(script.matches("apt-get update").count(), 1, "only inside archive_indexes");
    assert_eq!(script.matches("apt-get install").count(), 1, "only inside archive_packages");
    // Nothing of the server's own is restarted by needrestart as apt runs, here or in a server's install.
    let settings = "export DEBIAN_FRONTEND=noninteractive NEEDRESTART_SUSPEND=1\n";
    assert!(in_self_host(installing, settings) < in_self_host(installing, "  archive_indexes\n"));
    assert!(at_line(&install, settings) < at_line(&install, "archive_indexes\n"));
}

/// Where `line` first starts a line of `script`.
fn at_line(script: &str, line: &str) -> usize {
    script.find(&format!("\n{line}")).unwrap_or_else(|| panic!("no line {line:?}"))
}

/// Where self-host names previews, given what this run is told and what the last one wrote: its `kept` and
/// `previews_domain_for`, run on a settings file of `kept` and the domain the apps are at.
fn self_host_previews(kept: &str, told: Option<&str>, domain: &str) -> String {
    let script = std::fs::read_to_string(SELF_HOST).unwrap();
    let dir = TempDir::new("self-host-previews");
    let settings = dir.path().join("control-plane.env");
    std::fs::write(&settings, kept).unwrap();
    let mut command = Command::new("bash");
    command
        .args(["-euo", "pipefail", "-c"])
        .arg(format!(
            "env_file=\"$1\"\n{}{}previews_domain_for \"$2\"",
            function(&script, "kept"),
            function(&script, "previews_domain_for")
        ))
        .arg("previews")
        .arg(&settings)
        .arg(domain)
        .env_remove("WEFT_PREVIEWS_DOMAIN");
    if let Some(told) = told {
        command.env("WEFT_PREVIEWS_DOMAIN", told);
    }
    let out = command.output().unwrap();
    assert!(out.status.success(), "{}", said(&out));
    String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
}

/// Previews on a domain of their own (decision 0173) stay there when self-host runs again, and previews under the
/// apps' domain follow it when it changes.
#[test]
fn self_host_keeps_previews_on_a_domain_of_their_own() {
    let first = "";
    let kept_own = "WEFT_PLATFORM_DOMAIN=example.com\nWEFT_PREVIEWS_DOMAIN=example-previews.dev\n";
    let kept_under = "WEFT_PLATFORM_DOMAIN=example.com\nWEFT_PREVIEWS_DOMAIN=preview.example.com\n";
    assert_eq!(self_host_previews(first, None, "example.com"), "preview.example.com");
    assert_eq!(
        self_host_previews(first, Some("example-previews.dev"), "example.com"),
        "example-previews.dev"
    );
    assert_eq!(self_host_previews(kept_own, None, "example.com"), "example-previews.dev");
    assert_eq!(self_host_previews(kept_own, None, "example.org"), "example-previews.dev");
    assert_eq!(self_host_previews(kept_under, None, "example.org"), "preview.example.org");
    assert_eq!(self_host_previews(kept_own, Some("other-previews.dev"), "example.com"), "other-previews.dev");
    let script = std::fs::read_to_string(SELF_HOST).unwrap();
    let settings = function(&script, "write_settings");
    in_self_host(settings, "echo \"WEFT_PREVIEWS_DOMAIN=$previews_domain\"");
}

const HEAVY_WORKFLOW: &str = include_str!("../../../.github/workflows/heavy.yml");

/// A release waits on the suites the PRD holds it to (decision 0174), each a job of the heavy workflow by that name, so
/// a job renamed there cannot leave a release waiting on nothing.
#[test]
fn a_release_waits_on_the_conformance_upgrade_and_load_suites() {
    let waits = RELEASE_WORKFLOW
        .lines()
        .find_map(|line| line.trim().strip_prefix("WAITS_ON: "))
        .expect("the Release workflow names the suites it waits on");
    let waits: Vec<&str> = waits.split_whitespace().collect();
    assert_eq!(waits, ["conformance-judge", "upgrade", "load"]);
    for job in waits {
        assert!(HEAVY_WORKFLOW.contains(&format!("\n  {job}:\n")), "heavy.yml has no job {job}");
    }
}

#[path = "self_host_tests.rs"]
mod self_host_tests;
