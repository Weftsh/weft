//! The runtime service the install sets up (decision 0132).

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use weft_testkit::TempDir;

use super::tests::{at, script};

fn unit<'a>(script: &'a str, name: &str) -> &'a str {
    let start = at(script, &format!("cat > /etc/systemd/system/{name} <<'WEFT_UNIT'\n"));
    let body = &script[start..];
    &body[..at(body, "\nWEFT_UNIT\n")]
}

#[test]
fn runs_the_runtime_service_as_root_from_a_copy_the_weft_user_cannot_change() {
    let script = script();
    let service = unit(&script, "weft-runtime.service");
    assert!(!service.contains("User="), "as root: {service}");
    assert!(
        service.contains("\nExecStart=/usr/local/lib/weft/runtime/current/weft-agent runtime\n"),
        "never the weft user's releases, which that user could change: {service}"
    );
    for setting in [
        "Environment=WEFT_DATA_DIR=/var/lib/weft\n",
        "Environment=WEFT_RUNTIME_HOME=/var/lib/weft-runtime\n",
        "Environment=WEFT_RUNTIME_SOCKET=/run/weft-runtime/socket\n",
        "Environment=WEFT_RELEASES=https://github.com/weftsh/weft/releases/download\n",
        "StateDirectoryMode=0700\n",
        "RuntimeDirectoryMode=0755\n",
        "KillMode=process\n",
        "Restart=always\n",
    ] {
        assert!(service.contains(setting), "{setting:?} in {service}");
    }
    let copy = &script[at(&script, "# runtime copy: begin")..at(&script, "# runtime copy: end")];
    assert!(!copy.contains("-o ") && !copy.contains("weft_user"), "root's: {copy}");
    assert!(at(&script, "tar -xzf") < at(&script, "# runtime copy: begin"), "from the release it checked");
    assert!(!script.contains("{runtime}") && !copy.contains("{version}"), "{copy}");
}

#[test]
fn tells_the_agent_where_the_runtime_service_answers_and_starts_it_first() {
    let script = script();
    assert!(
        script.contains("\nWEFT_RUNTIME_SOCKET=/run/weft-runtime/socket\nWEFT_SETTINGS\n"),
        "in agent.env"
    );
    let agent = unit(&script, "weft-agent.service");
    assert!(
        agent.contains("\nAfter=network-online.target weft-firewall.service weft-runtime.service\n"),
        "{agent}"
    );
    assert!(agent.contains("\nWants=network-online.target weft-runtime.service\n"), "{agent}");
    // Ahead of buildah so heartbeats keep running under a heavy Dockerfile build (decision 0194).
    assert!(agent.contains("\nCPUWeight=500\n"), "{agent}");
    assert!(agent.contains("\nNice=-5\n"), "{agent}");
    assert!(agent.contains("\nOOMScoreAdjust=-500\n"), "{agent}");
    // Open-file ceiling for Dockerfile builds and the runtime that starts apps (decision 0204).
    assert!(agent.contains("\nLimitNOFILE=65536\n"), "{agent}");
    let runtime = unit(&script, "weft-runtime.service");
    assert!(runtime.contains("\nLimitNOFILE=65536\n"), "{runtime}");
    assert!(script.contains("systemctl enable weft-firewall weft-runtime weft-agent weft-router "));
    assert!(script.contains("systemctl restart weft-firewall weft-runtime weft-agent "));
}

/// Runs the install's copy of the agent's program for the runtime service into `programs`, as the user running
/// the test, from a release whose agent says `agent`.
fn copy_release(programs: &std::path::Path, version: &str, agent: &str) {
    let script = script().replace("0.1.0", version);
    let section = &script[at(&script, "# runtime copy: begin")..at(&script, "# runtime copy: end")];
    let unpacked = TempDir::new("unpacked");
    std::fs::write(unpacked.path().join("weft-agent"), agent).unwrap();
    let out = Command::new("bash")
        .env("LC_ALL", "C")
        .args(["-c", &format!("set -euo pipefail\n{section}")])
        .env("runtime_programs", programs)
        .env("tmp", unpacked.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn lays_out_the_runtime_services_copy_keeping_none_of_the_releases_before() {
    let dir = TempDir::new("runtime");
    let programs = dir.path().join("runtime");
    copy_release(&programs, "0.1.0", "agent 0.1.0");
    let agent = programs.join("current/weft-agent");
    assert_eq!(std::fs::read_to_string(&agent).unwrap(), "agent 0.1.0");
    assert_eq!(std::fs::metadata(&agent).unwrap().permissions().mode() & 0o777, 0o755);

    std::fs::create_dir(programs.join(".0.2.0.partial")).unwrap();
    copy_release(&programs, "0.2.0", "agent 0.2.0");
    assert_eq!(std::fs::read_link(programs.join("current")).unwrap().display().to_string(), "0.2.0");
    assert_eq!(std::fs::read_to_string(programs.join("current/weft-agent")).unwrap(), "agent 0.2.0");
    let mut names: Vec<_> = std::fs::read_dir(&programs)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["0.2.0", "current"], "the copy before it, and nothing half-made, is gone");
}
