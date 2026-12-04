use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use weft_testkit::TempDir;

use super::*;

const TOKEN: &str = "a-token-of-at-least-thirty-two-chars";

fn settings<'a>(server: &'a ServerId, token: &'a str) -> InstallSettings<'a> {
    InstallSettings {
        server,
        control_plane: "https://cp.example.com/",
        agent_token: token,
        releases: "https://github.com/weftsh/weft/releases/download",
        version: "0.1.0",
    }
}

fn script() -> String {
    let server = ServerId::parse("srv_abc").unwrap();
    install_script(&settings(&server, TOKEN)).unwrap()
}

/// Where `needle` first appears in the script, failing if it does not.
fn at(script: &str, needle: &str) -> usize {
    script.find(needle).unwrap_or_else(|| panic!("no {needle:?} in the script"))
}

#[test]
fn installs_the_release_for_the_servers_processor_and_starts_both_services() {
    let script = script();
    assert!(script.contains("release=\"https://github.com/weftsh/weft/releases/download/v0.1.0\"\n"));
    assert!(script.contains("archive=\"weft-0.1.0-$target.tar.gz\"\n"));
    assert!(script.contains("WEFT_CONTROL_PLANE=https://cp.example.com\n"));
    assert!(script.contains("WEFT_SERVER_ID=srv_abc\n"));
    assert!(script.contains("chmod 0640 /etc/weft/agent.env"));
    assert!(
        script.contains("apt-get install -y -qq ca-certificates curl git iproute2 runc"),
        "apps run in containers"
    );
    let router_unit = script.split("weft-router.service").nth(1).unwrap_or_default();
    assert!(router_unit.contains("AmbientCapabilities=CAP_NET_BIND_SERVICE"), "{router_unit}");
    assert!(router_unit.contains("EnvironmentFile=/etc/weft/router.env"), "{router_unit}");
    assert!(
        script.contains("WEFT_ROUTER_TLS_LISTEN=0.0.0.0:$https_port\n"),
        "HTTPS, with certificates issued here"
    );
    // A reinstall puts the new release to work: restarting the agent signals it alone, so its apps keep serving.
    assert!(script.contains("systemctl restart weft-agent weft-router"));
    let agent_unit = script.split("weft-agent.service").nth(1).unwrap_or_default();
    let agent_unit = agent_unit.split("WEFT_UNIT").nth(1).unwrap_or_default();
    assert!(agent_unit.contains("KillMode=process"), "{agent_unit}");
    for placeholder in ["{releases}", "{version}", "{control_plane}", "{server}", "{agent_token}"] {
        assert!(!script.contains(placeholder), "{placeholder} is left in");
    }
}

#[test]
fn checks_the_release_against_its_checksums_before_installing_any_of_it() {
    let script = script();
    let sums = at(&script, "curl -fsSL \"$release/SHA256SUMS\"");
    let refused = at(&script, "does not match $release/SHA256SUMS: nothing was installed");
    assert!(
        script.contains("if [ -z \"$expected\" ] || [ \"$actual\" != \"$expected\" ]; then"),
        "unlisted is refused too"
    );
    assert!(sums < refused && refused < at(&script, "tar -xzf"), "checked before it is unpacked");
    assert!(refused < at(&script, "install -m 0755"), "checked before it is installed");
}

#[test]
fn keeps_the_ports_an_earlier_install_chose() {
    let script = script();
    let kept = at(&script, "if [ -f /etc/weft/router.env ]; then");
    let chosen = at(&script, "[ -n \"$http_port\" ] || http_port=\"$(router_port 80 8080)\"");
    assert!(kept < chosen, "what was kept is read before a port is chosen");
    assert!(script.contains("[ -n \"$https_port\" ] || https_port=\"$(router_port 443 8443)\""));
    assert!(script.contains("WEFT_ROUTER_LISTEN=0.0.0.0:$http_port\n"));
    assert!(
        script.contains("echo \"WEFT_ROUTER_URL=http://127.0.0.1:$http_port\" >> /etc/weft/agent.env"),
        "the agent finds it"
    );
}

/// Runs the script's port choice for 80, from 8080, with `held` (`port=program`, an empty program for a listener
/// `ss` names no program for) as what `ss` reports: the port chosen, and what it said.
fn choose_port(held: &str) -> (String, String) {
    let script = script();
    let functions = &script[at(&script, "# ports: begin")..at(&script, "# ports: end")];
    let dir = TempDir::new("install-ports");
    let ss = dir.path().join("ss");
    std::fs::write(
        &ss,
        "#!/bin/sh\nport=\"${2##*:}\"\nfor held in $HELD; do\n  case \"$held\" in\n    \"$port=\"*) name=\"${held#*=}\"\n      \
         if [ -n \"$name\" ]; then echo \"LISTEN 0 511 0.0.0.0:$port 0.0.0.0:* users:((\\\"$name\\\",pid=10,fd=6))\"\n      \
         else echo \"LISTEN 0 511 0.0.0.0:$port 0.0.0.0:*\"; fi ;;\n  esac\ndone\n",
    )
    .unwrap();
    std::fs::set_permissions(&ss, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", dir.path().display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new("bash")
        .arg("-c")
        .arg(format!("set -euo pipefail\n{functions}\nrouter_port 80 8080"))
        .env("PATH", path)
        .env("HELD", held)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    (String::from_utf8(out.stdout).unwrap().trim().to_owned(), String::from_utf8(out.stderr).unwrap())
}

#[test]
fn gives_the_router_port_80_when_it_is_free() {
    assert_eq!(choose_port("443=nginx"), ("80".to_owned(), String::new()));
}

#[test]
fn gives_the_router_the_next_free_port_when_another_program_holds_80_and_says_which() {
    let (port, said) = choose_port("80=nginx 8080=");
    assert_eq!(port, "8081");
    assert_eq!(said.trim(), "port 80 is held by nginx, so Weft's router takes 8081 instead");
    let (port, said) = choose_port("80=");
    assert_eq!(port, "8080");
    assert!(said.contains("held by another program"), "{said}");
}

#[test]
fn carries_secrets_inside_the_script_never_as_arguments() {
    let script = script();
    let line = script.lines().find(|l| l.contains("a-token-of-at-least")).unwrap();
    assert_eq!(
        line, "WEFT_AGENT_TOKEN=a-token-of-at-least-thirty-two-chars",
        "only inside the quoted heredoc"
    );
}

#[test]
fn is_read_whole_before_any_of_it_runs() {
    let script = script();
    let lines: Vec<&str> = script.lines().collect();
    let opens = lines.iter().position(|l| *l == "install_weft() {").unwrap();
    assert!(lines[..opens].iter().all(|l| l.starts_with('#') || l.starts_with("set ")), "{script}");
    assert_eq!(lines[lines.len() - 2..], ["}", "install_weft </dev/null"]);
}

#[test]
fn refuses_a_setting_that_could_break_out_of_the_script() {
    let server = ServerId::parse("srv_abc").unwrap();
    for token in ["x\nrm -rf /", "x WEFT_SETTINGS", "$(reboot)", "'quoted'"] {
        assert!(install_script(&settings(&server, token)).is_err(), "{token:?}");
    }
}
