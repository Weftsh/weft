//! What the install writes, the uninstall takes away (decision 0063). No list of paths is kept here: the whole install
//! script runs in a folder that stands in for the server, then the uninstall it left there, and what is in the folder
//! afterwards and was not before is what Weft leaves behind.

use std::collections::BTreeSet;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

use weft_testkit::TempDir;

use super::super::tests::script_for;
use crate::lockdown::{APT_SETTINGS, SSH_DROP_IN, SYSCTL_SETTINGS};

/// Every place on a server the script could write to, taken into the folder instead.
const PLACES: [&str; 9] =
    ["/etc/", "/var/", "/usr/", "/opt/", "/run/", "/srv/", "/root/", "/home/", "/proc/sys/"];

/// The machine's own programs the scripts may run. Any other they call is one of [`STAND_INS`], or is not found: a test
/// never installs a package, stops a service or kills a process here.
const REAL: &str = "awk bash cat chmod cmp cut env find grep head ln mkdir mktemp mv readlink rm rmdir sed seq \
    sha256sum sh tail uname";

/// The SHA-256 of nothing, which is what the stand-in for `curl` downloads.
const OF_NOTHING: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// An Ubuntu 24.04 whose AppArmor holds user namespaces back and whose CRIU comes from its PPA: the server the install
/// writes the most on. `{server}` is the folder, `{sums}` the release's.
const STAND_INS: [(&str, &str); 27] = [
    ("apparmor_parser", ""),
    ("apt-cache", "[ -f {server}/etc/apt/preferences.d/weft-criu ] && echo '  Candidate: 4.0'; exit 0"),
    ("apt-get", ""),
    ("chgrp", ""),
    ("chown", ""),
    ("curl", "case \"$2\" in */SHA256SUMS) printf '{sums}' > \"$4\" ;; *) : > \"$4\" ;; esac"),
    ("getent", ""),
    ("id", "[ \"$1\" = -u ] && echo 0; exit 0"),
    (
        "install",
        "n=$#; while [ $n -gt 0 ]; do a=$1; shift; n=$((n - 1)); case $a in -o | -g) shift; n=$((n - 1)) ;; \
         *) set -- \"$@\" \"$a\" ;; esac; done; PATH=/usr/bin:/bin exec install \"$@\"",
    ),
    ("ip", ""),
    ("nft", ""),
    ("openssl", ""),
    ("pasta", "echo 'pasta 0.0~git20260120.386b5f5-1'"),
    ("pgrep", "exit 1"),
    ("pkill", ""),
    ("runc", ""),
    ("runuser", "shift 3; exec \"$@\""),
    ("setsid", "shift; exec \"$@\""),
    ("sleep", ""),
    ("ss", ""),
    ("sshd", ""),
    ("sysctl", ""),
    ("systemctl", ""),
    ("tar", "echo agent > \"$4/weft-agent\"; echo router > \"$4/weft-router\""),
    ("umount", ""),
    ("useradd", ""),
    ("userdel", ""),
];

/// `text` with every place on a server in the folder `server` instead.
fn moved(text: &str, server: &Path) -> String {
    let marked =
        PLACES.iter().fold(text.to_owned(), |text, place| text.replace(place, &format!("\0{place}")));
    marked.replace('\0', &server.display().to_string())
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Every file and link below `folder`, and every folder with Weft's name on it, as paths of the server's.
fn found(server: &Path, folder: &Path, into: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(folder).unwrap().map(Result::unwrap) {
        let path = format!("/{}", entry.path().strip_prefix(server).unwrap().display());
        let is_folder = entry.file_type().unwrap().is_dir();
        if is_folder {
            found(server, &entry.path(), into);
        }
        if !is_folder || path.contains("weft") {
            into.insert(path);
        }
    }
}

fn on(server: &Path) -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    found(server, server, &mut paths);
    paths
}

fn run(program: &str, script: &Path, bin: &Path, tmp: &Path) {
    let out = Command::new(program)
        .arg(script)
        .env_clear()
        .env("PATH", bin)
        .env("TMPDIR", tmp)
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && !said.contains("not found"), "{}: {said}", script.display());
}

/// What the install wrote on a server, and what of it was there still after the uninstall.
fn written_and_left(locked_down: bool, control_plane: bool) -> (BTreeSet<String>, BTreeSet<String>) {
    let dir = TempDir::new("left");
    let (server, bin, tmp) = (dir.path().join("server"), dir.path().join("bin"), dir.path().join("tmp"));
    for folder in [&bin, &tmp] {
        std::fs::create_dir_all(folder).unwrap();
    }
    for name in REAL.split_whitespace() {
        let program = ["/usr/bin", "/bin"].map(|at| Path::new(at).join(name));
        let program = program.iter().find(|path| path.exists()).unwrap_or_else(|| panic!("no {name} here"));
        symlink(program, bin.join(name)).unwrap();
    }
    let sums = ["x86_64", "aarch64"]
        .map(|cpu| format!("{OF_NOTHING}  weft-0.1.0-{cpu}-unknown-linux-musl.tar.gz\\n"))
        .concat();
    for (name, body) in STAND_INS {
        let body = body.replace("{server}", &server.display().to_string()).replace("{sums}", &sums);
        write(&bin.join(name), &format!("#!/bin/sh\n{body}\n"));
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    // What an Ubuntu has of its own where the install writes; userdel takes weft's line out of the first two.
    for (path, text) in [
        ("etc/subuid", ""),
        ("etc/subgid", ""),
        ("etc/os-release", "ID=ubuntu\nVERSION_CODENAME=noble\n"),
        ("etc/apparmor.d/runc", "profile runc /usr/sbin/runc flags=(unconfined) {}\n"),
        ("etc/apt/apt.conf.d/20auto-upgrades", ""),
        ("etc/sysctl.d/README", ""),
        ("etc/systemd/system/theirs.service", ""),
        ("usr/local/bin/theirs", ""),
        ("proc/sys/kernel/apparmor_restrict_unprivileged_userns", "1\n"),
    ] {
        write(&server.join(path), text);
    }
    if control_plane {
        write(&server.join("etc/weft/control-plane.env"), "WEFT_BIND=127.0.0.1:8080\n");
    }
    let before = on(&server);
    let install = dir.path().join("install.sh");
    write(&install, &moved(&script_for(locked_down), &server));
    run("/bin/bash", &install, &bin, &tmp);
    let written = on(&server).difference(&before).cloned().collect();
    run("/bin/sh", &server.join("usr/local/bin/weft-uninstall"), &bin, &tmp);
    let after = on(&server);
    let gone: Vec<_> = before.difference(&after).collect();
    assert!(gone.is_empty(), "the server's own: {gone:?}");
    assert!(server.join("etc/containers/registries.conf.d").is_dir(), "buildah's own folder stays");
    (written, after.difference(&before).cloned().collect())
}

/// `99-weft-dockerhub.conf` stayed, and went on deciding where the server's own podman looked for an image.
#[test]
fn nothing_the_install_writes_is_left_but_what_a_decision_says_stays() {
    for control_plane in [false, true] {
        let (written, left) = written_and_left(false, control_plane);
        // The parts only some servers get ran as well, or this would say nothing of them.
        for path in [
            "/etc/containers/registries.conf.d/99-weft-dockerhub.conf",
            "/etc/apparmor.d/usr.bin.pasta",
            "/etc/apt/preferences.d/weft-criu",
            "/usr/local/lib/weft/runtime/current",
            "/var/lib/weft/releases/current",
        ] {
            assert!(written.contains(path), "no {path} in {written:?}");
        }
        assert_eq!(left, BTreeSet::new(), "with a control plane beside it: {control_plane}");

        // A server Weft made keeps what closes it (decision 0108).
        let (_, left) = written_and_left(true, control_plane);
        let stays = [SSH_DROP_IN, APT_SETTINGS, SYSCTL_SETTINGS].map(str::to_owned);
        assert_eq!(left, BTreeSet::from(stays), "with a control plane beside it: {control_plane}");
    }
}
