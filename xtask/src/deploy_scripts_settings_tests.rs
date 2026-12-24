use super::sandbox::{HealthServer, Sandbox, repo_root};
use super::settings::problems;

const CADDY: &str = "https://mcp.weft.sh {\n\tbind 127.0.0.1\n}\n";
const CHANGELOG: &str = "# Changelog\n\n## Unreleased\n\n- 0.1.12 is next.\n\n## 0.2.0-rc.1 (2026-12-23)\n\n\
                         ## 0.1.11 (2026-12-22)\n\n### 0.1.10\n";

/// What is wrong with a file whose third line is `line`.
fn conf(line: &str) -> Vec<String> {
    problems(&format!("# Why\n\n{line}\n"), CADDY, CHANGELOG)
}

#[test]
fn only_a_public_setting_whose_address_caddy_serves_may_stand_in_the_repository() {
    assert_eq!(conf("WEFT_MCP_URL=https://mcp.weft.sh"), Vec::<String>::new());
    for refused in [
        "WEFT_SECRET_KEY=made-up",
        "WEFT_MCP_URL=https://mcp.weft.sh WEFT_TOKEN=made-up",
        "WEFT_MCP_URL=https://mcp.weft.dev",
        "WEFT_MCP_URL=https://mcp.weft.sh/",
        "LD_PRELOAD=/tmp/made-up.so",
        "WEFT_MCP_URL",
        "WEFT_RELEASES_URL=https://releases.example",
    ] {
        let found = conf(refused);
        assert!(found.len() == 1 && found[0].contains("control-plane.public.env:3:"), "{refused}: {found:?}");
    }
}

/// `WEFT_RELEASE_VERSION=0.1.12` on the day 0.1.11 was the newest: every server would have been sent for a release that
/// is not there (decision 0245).
#[test]
fn the_release_named_for_the_servers_has_a_section_of_its_own_in_the_changelog() {
    for named in [
        "",
        "# WEFT_RELEASE_VERSION=<version>",
        "WEFT_RELEASE_VERSION=0.1.11",
        "WEFT_RELEASE_VERSION=0.2.0-rc.1",
    ] {
        assert_eq!(conf(named), Vec::<String>::new(), "{named}");
    }
    for refused in ["0.1.12", "", "v0.1.11", "0.1.1", "0.1.10", "Unreleased", "\"0.1.11\"", "0.1.11 # newest"]
    {
        let found = conf(&format!("WEFT_RELEASE_VERSION={refused}"));
        assert!(
            found.len() == 1
                && found[0].starts_with(".github/deploy/control-plane.public.env:3: WEFT_RELEASE_VERSION ")
                && found[0].contains("CHANGELOG.md"),
            "{refused}: {found:?}"
        );
    }
}

/// A value the control plane refuses to start with (decision 0262) is told of before the merge, not by a deploy that is
/// put back. systemd hands over what stands after the `=`, a comment there too.
#[test]
fn whether_the_control_planes_log_lines_are_sent_is_a_value_it_starts_with() {
    for taken in [
        "WEFT_POSTHOG_LOGS=1",
        "WEFT_POSTHOG_LOGS=0",
        "WEFT_POSTHOG_LOGS_LEVEL=error",
        "WEFT_POSTHOG_LOGS_LEVEL=warn",
        "WEFT_POSTHOG_LOGS_LEVEL=info",
    ] {
        assert_eq!(conf(taken), Vec::<String>::new(), "{taken}");
    }
    for (name, refused) in [
        ("WEFT_POSTHOG_LOGS", ["true", "2", "", "1 # on"]),
        ("WEFT_POSTHOG_LOGS_LEVEL", ["debug", "INFO", "1", "info # all"]),
    ] {
        for value in refused {
            let found = conf(&format!("{name}={value}"));
            let says = format!(".github/deploy/control-plane.public.env:3: {name} ");
            assert!(found.len() == 1 && found[0].starts_with(&says), "{name}={value}: {found:?}");
        }
    }
    // The key they are sent with is on the server alone.
    assert!(conf("WEFT_POSTHOG_KEY=made-up")[0].contains("/etc/weft/control-plane.env"));
}

#[test]
fn a_deploys_settings_are_read_before_the_control_plane_starts_again() {
    let box_env = Sandbox::with_settings("settings");
    let health = HealthServer::start("200 OK");
    let out = box_env.run_install(&health.url, "5e771465");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(std::fs::read_to_string(&box_env.settings).expect("settings"), "new-settings\n");
    // Read after the unit's own file, so that what stands in the repository is what holds.
    let unit = std::fs::read_to_string(box_env.settings.with_extension("conf")).expect("the drop-in");
    assert_eq!(unit, format!("[Service]\nEnvironmentFile=-{}\n", box_env.settings.display()));
    let log = std::fs::read_to_string(&box_env.systemctl_log).expect("systemctl log");
    let at = |what: &str| log.lines().position(|line| line == what);
    assert!(at("daemon-reload").is_some(), "{log}");
    assert!(at("daemon-reload") < at("restart weft-control-plane"), "{log}");
}

/// One that does not come up healthy leaves the settings as they were: the ones before it, or none.
#[test]
fn a_deploy_put_back_puts_its_settings_back() {
    for before in [None, Some("old-settings\n")] {
        let box_env = Sandbox::with_settings("settings-back");
        if let Some(before) = before {
            std::fs::create_dir_all(box_env.settings.parent().expect("a folder")).expect("mkdir");
            std::fs::write(&box_env.settings, before).expect("old settings");
        }
        let health = HealthServer::start("500 Internal Server Error");
        assert!(!box_env.run_install(&health.url, "badc0ffe").status.success());
        assert_eq!(std::fs::read_to_string(&box_env.settings).ok().as_deref(), before);
    }
}

/// The step that puts a deploy back from the runner does the same as `install.sh`: it is the other half of one promise.
#[test]
fn the_workflows_own_way_back_puts_the_settings_back_too() {
    let workflow =
        std::fs::read_to_string(repo_root().join(".github/workflows/deploy.yml")).expect("deploy.yml");
    let (_, back) = workflow.split_once("Roll back to the previous deploy").expect("the step");
    let at = |what: &str| back.find(what).unwrap_or_else(|| panic!("the way back has no {what}"));
    assert!(at("rm -f \"$settings\"") < at("systemctl restart weft-control-plane"));
}
