//! Whatever stops an install as it writes, the server's agent has whole files to start from (decision 0069).

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

use weft_testkit::TempDir;

use super::tests::at;
use super::*;

/// What a server has that a test's machine may not, and the router's ports.
const STAND_INS: &str = "systemctl() { :; }\nsysctl() { :; }\nsshd() { :; }\narchive_packages() { :; }\n\
                         http_port=80\nhttps_port=443\numask 022\n";

/// The install of a server Weft made, which writes everything there is to write.
fn script() -> String {
    let server = ServerId::parse("srv_abc").unwrap();
    install_script(&InstallSettings {
        server: &server,
        control_plane: "https://cp.example.com",
        agent_token: "a-token-of-at-least-thirty-two-chars",
        releases: "https://github.com/weftsh/weft/releases/download",
        version: "0.1.0",
        release_key: None,
        locked_down: true,
    })
    .unwrap()
}

/// Runs what `script` writes to the server, but for the agent's settings (`install_agent_env_tests.rs`), below `root`,
/// after `stand_ins`.
fn writes(script: &str, root: &Path, stand_ins: &str) -> Output {
    let sections = [
        ("# whole: begin", "# whole: end"),
        ("# Unqualified Dockerfile image names", "releases=/var/lib/weft/releases\n"),
        ("# Run before every start of the agent", "install -d -o root -g weft"),
        ("rm -f /var/lib/weft/server-key", "# Whether the router serving may hand itself over"),
    ];
    let section = |(from, to)| &script[at(script, from)..at(script, to)];
    let mut body = sections.map(section).join("\n");
    for path in ["/etc/", "/usr/local/", "/var/lib/weft", "/run/sshd"] {
        body = body.replace(path, &format!("{}{path}", root.display()));
    }
    Command::new("bash")
        .args(["-uo", "pipefail", "-c", &format!("{STAND_INS}{stand_ins}\n{body}")])
        .env("tmp", root.join("release"))
        .output()
        .unwrap()
}

/// Every file below `folder` but the runtime service's own copy of the agent: its text and its mode.
fn files(folder: &Path) -> BTreeMap<String, (String, u32)> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(folder).unwrap().map(Result::unwrap) {
        let (path, name) = (entry.path(), entry.file_name().into_string().unwrap());
        if !path.is_dir() {
            let mode = std::os::unix::fs::PermissionsExt::mode(&entry.metadata().unwrap().permissions());
            found.insert(name, (std::fs::read_to_string(&path).unwrap(), mode & 0o777));
        } else if name != "runtime" && name != "release" {
            found.extend(files(&path));
        }
    }
    found
}

/// A full disk takes some of a file and then no more; a folder may also be one nothing can be put in.
#[test]
fn an_install_that_cannot_write_a_file_leaves_the_one_that_was_there() {
    let server = TempDir::new("install-whole");
    let (root, script) = (server.path(), script());
    for folder in
        ["etc/weft", "etc/systemd/system", "etc/apt/apt.conf.d", "etc/sysctl.d", "usr/local/bin", "release"]
    {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    std::fs::write(root.join("release/weft-agent"), "agent").unwrap();
    let ran = writes(&script, root, "set -e");
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let installed = files(root);
    for (name, mode) in [
        ("agent-trial", 0o755),
        ("weft-uninstall", 0o755),
        ("edge-addresses", 0o755),
        ("router.env", 0o644),
        ("firewall.nft", 0o644),
        ("weft-firewall.service", 0o644),
        ("weft-agent.service", 0o644),
        ("weft-runtime.service", 0o644),
        ("weft-router.service", 0o644),
        ("00-weft.conf", 0o644),
    ] {
        assert!(
            installed.get(name).is_some_and(|(text, as_kept)| !text.is_empty() && *as_kept == mode),
            "{name}"
        );
    }
    // What an earlier install left, which this one would change every line of.
    for folder in ["etc", "usr/local/bin", "usr/local/lib"] {
        let older =
            format!("find {} -type f ! -path '*/runtime/*' -exec sed -i 's/^/older /' {{}} +", folder);
        assert!(Command::new("sh").args(["-c", &older]).current_dir(root).status().unwrap().success());
    }
    let before = files(root);
    assert!(before.len() == installed.len() && before.iter().all(|(name, was)| installed[name].0 != was.0));
    // Every write is tried, though the install stops at the first that fails.
    let full = "cat() { head -c 20; return 1; }";
    writes(&script, root, full);
    assert_eq!(files(root), before);
    for fails in [full, "chmod() { return 1; }", "mv() { return 1; }"] {
        assert!(!writes(&script, root, &format!("set -e\n{fails}")).status.success(), "{fails}");
        assert_eq!(files(root), before, "{fails}");
    }
    assert!(writes(&script, root, "set -e").status.success());
    assert_eq!(files(root), installed, "all of it is this install's again");
}

/// The connection an install came over is cut as it writes a file.
#[test]
fn an_install_stopped_as_it_writes_leaves_no_half_of_a_file() {
    let server = TempDir::new("install-whole-stopped");
    let (settings, script) = (server.path().join("router.env"), script());
    std::fs::write(&settings, "WEFT_DATA_DIR=/var/lib/weft\n").unwrap();
    let whole = &script[at(&script, "# whole: begin")..at(&script, "# whole: end")];
    let back = &script[at(&script, "agent_back() {")..at(&script, "# An agent that updates itself")];
    let stopped = "cat() { head -c 20; kill -TERM $$; }";
    let ran = Command::new("bash")
        .args(["-euc", &format!("{stopped}\n{whole}\n{back}\nwhole \"$1\" <<<\"$(seq 100)\"\n"), "bash"])
        .arg(&settings)
        .env("tmp", server.path().join("unpacked"))
        .env("agent_was", "inactive")
        .output()
        .unwrap();
    assert!(!ran.status.success());
    let left: Vec<_> = files(server.path()).into_iter().map(|(name, (text, _))| (name, text)).collect();
    assert_eq!(left, [("router.env".to_owned(), "WEFT_DATA_DIR=/var/lib/weft\n".to_owned())]);
}
