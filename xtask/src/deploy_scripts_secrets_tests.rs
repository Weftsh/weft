//! Whose group the control plane's files in `/etc/weft` are given to by a deploy (decision 0205): the group it runs in
//! alone where it has one, `weft`'s, which the agent and every app run in, only where that is how it reads them, and
//! none other than they have where that cannot be told.

use std::path::Path;
use std::process::{Command, Output};

use super::sandbox::{repo_root, write_executable};

/// How systemd says the control plane's unit runs, and the groups of the weft user beside its own.
struct Host {
    unit: &'static str,
    weft_also_in: &'static str,
}

const OWN_USER: Host = Host { unit: "LoadState=loaded\nUser=control\nGroup=\n", weft_also_in: "" };

struct Ran {
    out: Output,
    /// What `chown` and `chgrp` were called with, each path under the tree's top as `./`.
    calls: Vec<String>,
}

/// Runs `etc-weft.sh <what>` on a tree holding the agent's settings and the control plane's, on `host`. Nothing in it
/// can really be given to another user, so `stat` says every file is in `in_group`.
fn etc_weft(what: &str, host: &Host, in_group: &str) -> Ran {
    let root = std::env::temp_dir().join(format!(
        "weft-etc-secrets-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let (etc, shims, log) = (root.join("weft"), root.join("shims"), root.join("calls"));
    std::fs::create_dir_all(etc.join("keys")).unwrap();
    for file in ["agent.env", "router.env", "firewall.nft", "control-plane.env", "app.pem", "keys/more.pem"] {
        std::fs::write(etc.join(file), "secret\n").unwrap();
    }
    shim_host(&shims, host, in_group, &log);
    let bash = |args: &[&str]| {
        Command::new("bash")
            .args(args)
            .env("PATH", format!("{}:{}", shims.display(), std::env::var("PATH").unwrap()))
            .env("WEFT_DEPLOY_ETC_WEFT", &etc)
            .output()
            .unwrap()
    };
    assert!(
        bash(&["-c", "chmod 0750 $WEFT_DEPLOY_ETC_WEFT{,/keys} && chmod -R o-rwx $WEFT_DEPLOY_ETC_WEFT"])
            .status
            .success()
    );
    let out = bash(&[&repo_root().join(".github/deploy/etc-weft.sh").display().to_string(), what]);
    let calls = std::fs::read_to_string(&log).unwrap_or_default();
    let calls = calls.lines().map(|call| call.replace(&etc.display().to_string(), ".")).collect();
    std::fs::remove_dir_all(&root).unwrap();
    Ran { out, calls }
}

fn shim_host(shims: &Path, host: &Host, in_group: &str, log: &Path) {
    let shim = |name: &str, body: &str| write_executable(&shims.join(name), &format!("#!/bin/sh\n{body}\n"));
    shim("systemctl", &format!("[ \"$1\" = show ] && printf '{}'", host.unit.replace('\n', "\\n")));
    shim("getent", "case \"$2\" in weft|control|root) echo \"$2:x:7:\" ;; *) exit 2 ;; esac");
    let groups = host.weft_also_in;
    shim(
        "id",
        &format!(
            "case \"$1 $2\" in\n  '-u weft') echo 7 ;;\n  '-u control') echo 8 ;;\n  '-u root') echo 0 ;;\n  \
             '-g 8') echo control ;;\n  '-g 0') echo root ;;\n  '-nG weft') echo 'weft {groups}' ;;\n  \
             *) exit 1 ;;\nesac"
        ),
    );
    for name in ["chown", "chgrp"] {
        shim(name, &format!("echo \"{name} $*\" >> '{}'", log.display()));
    }
    // Directories as they should be; files in the group the test says, readable by weft when that is weft's.
    shim(
        "stat",
        &format!(
            "case \"$2\" in %U) echo root ;; %a) exec /usr/bin/stat \"$@\" ;; %G) case \"$3\" in\n  \
             */agent.env|*/router.env|*/firewall.nft) echo weft ;;\n  *) if [ -d \"$3\" ]; then echo weft; else echo {in_group}; fi ;;\n\
             esac ;; esac"
        ),
    );
    let readable = if in_group == "weft" { 0 } else { 1 };
    shim("runuser", &format!("case \"$5\" in -x) exit 0 ;; *) exit {readable} ;; esac"));
    shim("su", "exit 1");
}

fn said(ran: &Ran) -> String {
    String::from_utf8_lossy(&ran.out.stdout).into_owned() + &String::from_utf8_lossy(&ran.out.stderr)
}

#[test]
fn a_deploy_gives_the_control_planes_secrets_to_its_own_group_and_never_to_the_apps() {
    let healed = etc_weft("heal", &OWN_USER, "weft");
    assert!(healed.out.status.success(), "{}", said(&healed));
    for secret in ["./control-plane.env", "./app.pem", "./keys/more.pem"] {
        assert!(healed.calls.contains(&format!("chgrp control {secret}")), "{:?}", healed.calls);
        let to_weft =
            healed.calls.iter().find(|c| c.contains("weft") && (c.contains(secret) || c.contains("-R")));
        assert_eq!(to_weft, None, "what is weft's is the agent's and the apps'");
    }
    for agents in ["./agent.env", "./router.env", "./firewall.nft", ".", "./keys"] {
        let kept = |call: &String| {
            call.starts_with("chown root:weft ") && call.split(' ').any(|word| word == agents)
        };
        assert!(healed.calls.iter().any(kept), "{agents} stays in weft's group: {:?}", healed.calls);
    }
}

/// Where weft's group is how the control plane reads its files, it goes on doing so.
#[test]
fn a_control_plane_that_reads_its_secrets_as_weft_or_its_group_keeps_them() {
    for (why, host) in [
        ("runs as weft", Host { unit: "LoadState=loaded\nUser=weft\nGroup=\n", weft_also_in: "" }),
        (
            "runs in weft's group",
            Host { unit: "LoadState=loaded\nUser=control\nGroup=weft\n", weft_also_in: "" },
        ),
        ("runs in a group weft is in", Host { weft_also_in: "control", ..OWN_USER }),
    ] {
        let healed = etc_weft("heal", &host, "weft");
        assert!(healed.out.status.success(), "{why}: {}", said(&healed));
        assert_eq!(healed.calls, ["chown -R root:weft ."], "{why}");
        assert!(said(&healed).contains("give it a user of its own"), "{why}: {}", said(&healed));
    }
    let as_weft = Host { unit: "LoadState=loaded\nUser=weft\nGroup=\n", weft_also_in: "" };
    let verified = etc_weft("verify", &as_weft, "weft");
    assert!(verified.out.status.success(), "no deploy fails for it: {}", said(&verified));
}

/// A moment in which systemd does not answer is no reason to hand the apps' group what it could not read, nor to take
/// from the control plane what it could: each of its files stays whose it was, and the deploy goes on.
#[test]
fn where_nobody_can_say_whom_the_control_plane_runs_as_its_secrets_keep_the_group_they_have() {
    for (why, unit) in [
        ("is not a unit systemd knows", "LoadState=not-found\nUser=\nGroup=\n"),
        ("has a user nobody can find", "LoadState=loaded\nUser=gone\nGroup=\n"),
        ("has a systemd that says nothing", ""),
    ] {
        let host = Host { unit, weft_also_in: "" };
        let healed = etc_weft("heal", &host, "control");
        assert!(healed.out.status.success(), "{why}: {}", said(&healed));
        for call in &healed.calls {
            let theirs = [".env", ".pem"].iter().any(|end| call.contains(end))
                && !call.contains("agent.env")
                && !call.contains("router.env");
            assert!(
                call.starts_with("chown root:weft ./") || call.starts_with("chown root:weft . "),
                "{call}"
            );
            assert!(!theirs, "{why}: {call}");
        }
        assert!(healed.calls.iter().any(|c| c.contains("./agent.env")), "the agent's stay its own");
        assert!(said(&healed).contains("cannot tell"), "{why}: {}", said(&healed));
    }
    let silent = Host { unit: "", weft_also_in: "" };
    for group in ["control", "weft"] {
        let verified = etc_weft("verify", &silent, group);
        assert!(verified.out.status.success(), "no deploy fails for it in {group}: {}", said(&verified));
    }
}

#[test]
fn a_deploy_fails_where_a_secret_of_the_control_planes_is_left_to_the_apps_group() {
    let left = etc_weft("verify", &OWN_USER, "weft");
    assert!(!left.out.status.success());
    assert!(said(&left).contains("app.pem is in group weft, want control"), "{}", said(&left));
    let healed = etc_weft("verify", &OWN_USER, "control");
    assert!(healed.out.status.success(), "{}", said(&healed));
}
