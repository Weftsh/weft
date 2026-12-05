use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use weft_testkit::TempDir;

use super::*;
use crate::agent_trial::AGENT_TRIAL;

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
        script.contains(
            "apt-get install -y -qq ca-certificates curl git iproute2 nftables runc buildah passt uidmap"
        ),
        "apps run in containers, their ports closed to the outside, and Dockerfiles are built and run"
    );
    assert!(
        at(&script, "useradd") < at(&script, "subordinate_ids /etc/subuid\nsubordinate_ids /etc/subgid\n")
    );
    let router_unit = script.split("weft-router.service").nth(1).unwrap_or_default();
    assert!(router_unit.contains("AmbientCapabilities=CAP_NET_BIND_SERVICE"), "{router_unit}");
    assert!(router_unit.contains("EnvironmentFile=/etc/weft/router.env"), "{router_unit}");
    assert!(
        script.contains("WEFT_ROUTER_TLS_LISTEN=0.0.0.0:$https_port\n"),
        "HTTPS, with certificates issued here"
    );
    // A reinstall puts the new release to work: restarting the agent signals it alone, so its apps keep serving.
    assert!(script.contains("systemctl restart weft-firewall weft-agent weft-router"));
    let agent_unit = script.split("weft-agent.service").nth(1).unwrap_or_default();
    let agent_unit = agent_unit.split("WEFT_UNIT").nth(1).unwrap_or_default();
    assert!(agent_unit.contains("KillMode=process"), "{agent_unit}");
    // Its cgroup is its own, started in a subgroup of it, so its containers are held to their limits beside it.
    assert!(agent_unit.contains("Delegate=cpu memory pids\nDelegateSubgroup=agent\n"), "{agent_unit}");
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
    assert!(refused < at(&script, "# releases: begin"), "checked before it is installed");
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

/// The weft user's subordinate ids, as the script gives them in a file holding `before`: what the file then holds.
fn subordinate_ids(before: Option<&str>) -> String {
    let script = script();
    let function = &script[at(&script, "# subids: begin")..at(&script, "# subids: end")];
    let dir = TempDir::new("install-subids");
    let file = dir.path().join("subuid");
    if let Some(text) = before {
        std::fs::write(&file, text).unwrap();
    }
    let run = format!("set -euo pipefail\n{function}\nsubordinate_ids \"$1\"\nsubordinate_ids \"$1\"");
    let out = Command::new("bash").args(["-c", &run, "subids"]).arg(&file).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::read_to_string(&file).unwrap()
}

#[test]
fn gives_the_weft_user_subordinate_ids_after_every_range_given_before_once() {
    let others = "ubuntu:100000:65536\nlxd:1000000:1000000000\n";
    assert_eq!(subordinate_ids(Some(others)), format!("{others}weft:1001000000:65536\n"));
    assert_eq!(subordinate_ids(None), "weft:100000:65536\n", "the first range, where there were none");
    assert_eq!(
        subordinate_ids(Some("weft:300000:65536\n")),
        "weft:300000:65536\n",
        "kept from an earlier install"
    );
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

/// Runs `UNINSTALL` with every command it calls stood in for by one that writes down how it was called (`id` says
/// root, `pgrep` finds nothing left): what it would do to a server, in order.
fn uninstall_calls() -> (Vec<String>, String) {
    let dir = TempDir::new("uninstall");
    let log = dir.path().join("calls");
    for (name, body) in [
        ("id", "[ \"$1\" = -u ] && echo 0; exit 0"),
        ("pgrep", "exit 1"),
        ("systemctl", ""),
        ("pkill", ""),
        ("rm", ""),
        ("userdel", ""),
        ("sleep", ""),
        ("rmdir", ""),
        ("chgrp", ""),
        ("nft", ""),
    ] {
        let stand_in = dir.path().join(name);
        let line = format!("#!/bin/sh\necho \"{name} $*\" >> {}\n{body}\n", log.display());
        std::fs::write(&stand_in, line).unwrap();
        std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out =
        Command::new("/bin/sh").args(["-c", UNINSTALL]).env_clear().env("PATH", dir.path()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let calls = std::fs::read_to_string(&log).unwrap();
    let calls = calls.lines().filter(|l| !l.starts_with("id ")).map(str::to_owned).collect();
    (calls, String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn leaves_weft_uninstall_behind_which_takes_it_all_off_again() {
    let script = script();
    let body =
        script.split("<<'WEFT_UNINSTALL'\n").nth(1).and_then(|rest| rest.split("WEFT_UNINSTALL\n").next());
    assert_eq!(body, Some(UNINSTALL), "written as it is");
    assert!(at(&script, "chmod 0755 /usr/local/bin/weft-uninstall") < at(&script, "systemctl restart"));
    let (calls, said) = uninstall_calls();
    assert_eq!(
        calls,
        [
            "systemctl disable --now weft-agent weft-router weft-firewall",
            "pkill -KILL -u weft",
            "pgrep -u weft",
            "nft delete table inet weft",
            "rm -rf /var/lib/weft /etc/weft/agent.env /etc/weft/router.env /etc/weft/firewall.nft \
             /etc/systemd/system/weft-agent.service /etc/systemd/system/weft-router.service \
             /etc/systemd/system/weft-firewall.service /usr/local/bin/weft-agent /usr/local/bin/weft-router \
             /usr/local/lib/weft",
            "systemctl daemon-reload",
            "userdel weft",
            "rmdir /etc/weft",
            "rm -f /usr/local/bin/weft-uninstall",
        ],
        "the services stop for good before their apps, the apps before their ports open and what they kept goes"
    );
    assert_eq!(
        said.trim(),
        "Weft is off this server: its agent, router and apps are stopped, and what they kept is gone"
    );
    for path in [
        "/etc/weft",
        "/var/lib/weft",
        "/etc/systemd/system/weft-agent.service",
        "/etc/systemd/system/weft-firewall.service",
        "/etc/weft/firewall.nft",
        "/usr/local/bin/",
        "/usr/local/lib/weft",
    ] {
        assert!(script.contains(path), "the install makes {path}, which it takes off");
    }
}

/// One-command self-host (decision 0060) keeps its control plane's settings in `/etc/weft` beside the agent's:
/// `control-plane.env` holds `WEFT_SECRET_KEY`, which every sealed secret in the database needs. Removing that
/// server takes off only what the install made there, and leaves the folder to whatever else is in it.
#[test]
fn keeps_what_a_self_hosted_control_plane_keeps_in_etc_weft() {
    let (calls, _) = uninstall_calls();
    let removed: Vec<&str> = calls
        .iter()
        .filter(|call| call.starts_with("rm "))
        .flat_map(|call| call.split(' ').skip(2))
        .collect();
    assert!(!removed.contains(&"/etc/weft"), "{calls:?}");
    assert!(
        removed.contains(&"/etc/weft/agent.env") && removed.contains(&"/etc/weft/router.env"),
        "{calls:?}"
    );
    assert!(calls.iter().all(|call| !call.contains("control-plane")), "{calls:?}");
}

/// Apps listen on every address the server has; the rules that close their ports to everyone but the server are
/// the domain's, written as they are, loaded at every boot before any network comes up, and loaded now before the
/// agent starts again. No agent starts, so no app does, unless they are in place (decision 0076).
#[test]
fn closes_the_apps_ports_to_the_outside_before_the_agent_starts_any_app() {
    let script = script();
    let rules =
        script.split("<<'WEFT_FIREWALL'\n").nth(1).and_then(|rest| rest.split("WEFT_FIREWALL\n").next());
    assert_eq!(rules, Some(firewall_rules(FIREWALL_TABLE).as_str()), "the domain's rules, as they are");
    assert!(!script.contains("{firewall}"));
    let unit = script
        .split("weft-firewall.service <<'WEFT_UNIT'\n")
        .nth(1)
        .and_then(|u| u.split("WEFT_UNIT\n").next());
    let unit = unit.unwrap_or_default();
    assert!(unit.contains("ExecStart=/usr/sbin/nft -f /etc/weft/firewall.nft\n"), "{unit}");
    assert!(unit.contains("Before=network-pre.target\n"), "loaded before the network is up: {unit}");
    assert!(unit.contains("After=nftables.service\n"), "after a ruleset that starts by flushing all: {unit}");
    assert!(!unit.contains("ExecStop"), "stopping the unit leaves the ports closed: {unit}");
    let agent =
        script.split("weft-agent.service <<'WEFT_UNIT'\n").nth(1).and_then(|u| u.split("WEFT_UNIT\n").next());
    let agent = agent.unwrap_or_default();
    assert!(agent.contains("Requires=weft-firewall.service\n"), "{agent}");
    assert!(agent.contains("After=network-online.target weft-firewall.service\n"), "{agent}");
    assert!(script.contains("systemctl enable weft-firewall weft-agent weft-router"));
    assert!(
        at(&script, "cat > /etc/weft/firewall.nft")
            < at(&script, "systemctl restart weft-firewall weft-agent")
    );
}

#[test]
fn starts_both_services_from_the_release_the_agent_moves_checking_each_agent_start() {
    let script = script();
    let agent_unit =
        script.split("weft-agent.service <<'WEFT_UNIT'\n").nth(1).and_then(|u| u.split("WEFT_UNIT\n").next());
    let agent_unit = agent_unit.unwrap_or_default();
    let check = at(agent_unit, "ExecStartPre=/usr/local/lib/weft/agent-trial\n");
    assert!(check < at(agent_unit, "ExecStart=/var/lib/weft/releases/current/weft-agent\n"), "{agent_unit}");
    assert!(
        agent_unit.contains("StartLimitIntervalSec=0"),
        "systemd never gives up on the agent: {agent_unit}"
    );
    assert!(script.contains("ExecStart=/var/lib/weft/releases/current/weft-router\n"));
    assert!(!script.contains("ExecStart=/usr/local/bin/"), "the agent cannot move what it does not own");
    let body = script.split("<<'WEFT_TRIAL'\n").nth(1).and_then(|rest| rest.split("WEFT_TRIAL\n").next());
    assert_eq!(body, Some(AGENT_TRIAL), "written as it is");
    assert!(at(&script, "chmod 0755 /usr/local/lib/weft/agent-trial") < at(&script, "systemctl restart"));
    assert!(!script.contains("{agent_trial}"));
}

/// Runs the install's releases section on `releases`, as the user running the test, with a release unpacked whose
/// agent says `agent`; what it said on stderr.
fn install_release(releases: &std::path::Path, agent: &str) {
    let script = script();
    let section = &script[at(&script, "# releases: begin")..at(&script, "# releases: end")];
    let unpacked = TempDir::new("unpacked");
    std::fs::write(unpacked.path().join("weft-agent"), agent).unwrap();
    std::fs::write(unpacked.path().join("weft-router"), "router").unwrap();
    let out = Command::new("bash")
        .args([
            "-c",
            &format!("set -euo pipefail\nweft_user=\"$(id -un)\"\nweft_group=\"$(id -gn)\"\n{section}"),
        ])
        .env("releases", releases)
        .env("tmp", unpacked.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn points(releases: &std::path::Path, link: &str) -> Option<String> {
    std::fs::read_link(releases.join(link)).ok().map(|p| p.display().to_string())
}

#[test]
fn lays_the_release_out_for_the_agent_to_move_keeping_the_one_before() {
    let dir = TempDir::new("releases");
    let releases = dir.path().join("releases");
    install_release(&releases, "agent 0.1.0");
    assert_eq!(points(&releases, "current").as_deref(), Some("0.1.0"));
    assert_eq!(points(&releases, "previous"), None, "a first install has nothing before it");
    let agent = releases.join("current/weft-agent");
    assert_eq!(std::fs::read_to_string(&agent).unwrap(), "agent 0.1.0");
    assert_eq!(std::fs::metadata(&agent).unwrap().permissions().mode() & 0o777, 0o755);

    // Over a release the agent had moved to, on trial, with a release it went back from.
    std::fs::create_dir(releases.join("0.0.9")).unwrap();
    std::os::unix::fs::symlink("0.0.9", releases.join(".link")).unwrap();
    std::fs::rename(releases.join(".link"), releases.join("current")).unwrap();
    std::fs::write(releases.join("trial"), "0.0.9\n1\n").unwrap();
    std::fs::write(releases.join("went-back"), "0.0.8\nit did not start\n").unwrap();
    install_release(&releases, "agent 0.1.0, again");
    assert_eq!(points(&releases, "current").as_deref(), Some("0.1.0"));
    assert_eq!(points(&releases, "previous").as_deref(), Some("0.0.9"));
    assert!(!releases.join("trial").exists() && !releases.join("went-back").exists(), "installed by hand");
    assert_eq!(std::fs::read_to_string(releases.join("0.1.0/weft-agent")).unwrap(), "agent 0.1.0, again");

    // The same release again keeps the one before it.
    install_release(&releases, "agent 0.1.0, once more");
    assert_eq!(points(&releases, "previous").as_deref(), Some("0.0.9"));
    assert_eq!(
        std::fs::read_to_string(releases.join("current/weft-agent")).unwrap(),
        "agent 0.1.0, once more"
    );
    let mut names: Vec<_> = std::fs::read_dir(&releases)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["0.0.9", "0.1.0", "current", "previous"], "nothing half-made is left");
}
