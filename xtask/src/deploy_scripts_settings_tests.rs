use super::sandbox::{HealthServer, Sandbox, repo_root};
use super::settings::problems;

const CADDY: &str = "https://mcp.weft.sh {\n\tbind 127.0.0.1\n}\n";

#[test]
fn only_a_public_setting_whose_address_caddy_serves_may_stand_in_the_repository() {
    let conf = |line: &str| problems(&format!("# Why\n[Service]\n{line}\n"), CADDY);
    assert_eq!(conf("Environment=WEFT_MCP_URL=https://mcp.weft.sh"), Vec::<String>::new());
    for refused in [
        "Environment=WEFT_SECRET_KEY=made-up",
        "Environment=WEFT_MCP_URL=https://mcp.weft.sh WEFT_TOKEN=made-up",
        "Environment=WEFT_MCP_URL=https://mcp.weft.dev",
        "Environment=WEFT_MCP_URL=https://mcp.weft.sh/",
        "EnvironmentFile=/tmp/made-up",
        "ExecStartPre=/bin/true",
    ] {
        let found = conf(refused);
        assert!(found.len() == 1 && found[0].contains("control-plane.conf:3:"), "{refused}: {found:?}");
    }
}

#[test]
fn a_deploys_settings_are_read_before_the_control_plane_starts_again() {
    let box_env = Sandbox::with_settings("settings");
    let health = HealthServer::start("200 OK");
    let out = box_env.run_install(&health.url, "5e771465");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(std::fs::read_to_string(&box_env.settings).expect("settings"), "new-settings\n");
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
        let log = std::fs::read_to_string(&box_env.systemctl_log).expect("systemctl log");
        assert_eq!(log.lines().filter(|line| *line == "daemon-reload").count(), 2, "{log}");
    }
}

/// The step that puts a deploy back from the runner does the same as `install.sh`: it is the other half of one promise.
#[test]
fn the_workflows_own_way_back_puts_the_settings_back_too() {
    let workflow =
        std::fs::read_to_string(repo_root().join(".github/workflows/deploy.yml")).expect("deploy.yml");
    let (_, back) = workflow.split_once("Roll back to the previous deploy").expect("the step");
    let at = |what: &str| back.find(what).unwrap_or_else(|| panic!("the way back has no {what}"));
    assert!(at("rm -f \"$settings\"") < at("systemctl daemon-reload"));
    assert!(at("systemctl daemon-reload") < at("systemctl restart weft-control-plane"));
}
