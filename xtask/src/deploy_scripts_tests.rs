use super::sandbox::{HealthServer, Sandbox, repo_root, write_executable};
use super::shape;

#[test]
fn deploy_scripts_pass_bash_syntax_check() {
    assert_eq!(shape(&repo_root()), Vec::<String>::new());
}

#[test]
fn install_rejects_bad_checksum_without_touching_live_files() {
    let box_env = Sandbox::new("bad-sha");
    std::fs::write(
        box_env.stage.join("deploy.tgz.sha256"),
        "0000000000000000000000000000000000000000000000000000000000000000  deploy.tgz\n",
    )
    .expect("corrupt sha");

    let out = box_env.run_install("http://127.0.0.1:1/healthz", "deadbeef");
    assert!(!out.status.success(), "expected checksum mismatch to fail");
    assert_eq!(std::fs::read_to_string(box_env.site.join("index.html")).expect("site"), "old-site");
    assert_eq!(std::fs::read_to_string(box_env.dash.join("index.html")).expect("dash"), "old-dash");
    assert_eq!(
        std::fs::read_to_string(&box_env.record).expect("record"),
        "20200101T000000Z oldcommit\n",
        "deployed record must stay untouched on checksum failure"
    );
}

#[test]
fn install_swaps_atomically_and_records_commit_when_healthy() {
    let box_env = Sandbox::new("healthy");
    let health = HealthServer::start("200 OK");

    let out = box_env.run_install(&health.url, "abc12345");
    assert!(
        out.status.success(),
        "expected healthy install to succeed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read_to_string(box_env.site.join("index.html")).expect("site"), "new-site");
    assert_eq!(std::fs::read_to_string(box_env.dash.join("index.html")).expect("dash"), "new-dash");
    assert!(std::fs::read_to_string(&box_env.bin).expect("bin").contains("new-bin"));
    let recorded = std::fs::read_to_string(&box_env.record).expect("record");
    assert!(recorded.trim().ends_with(" abc12345"), "unexpected record: {recorded}");
    assert!(!box_env.stage.exists(), "staging dir should be removed after healthy deploy");
}

#[test]
fn install_rolls_back_to_previous_deploy_when_unhealthy() {
    let box_env = Sandbox::new("rollback");
    let health = HealthServer::start("500 Internal Server Error");

    let out = box_env.run_install(&health.url, "badc0ffe");
    assert!(!out.status.success(), "expected unhealthy install to fail and roll back");
    assert_eq!(std::fs::read_to_string(box_env.site.join("index.html")).expect("site"), "old-site");
    assert_eq!(std::fs::read_to_string(box_env.dash.join("index.html")).expect("dash"), "old-dash");
    assert!(std::fs::read_to_string(&box_env.bin).expect("bin").contains("old-bin"));
    assert_eq!(
        std::fs::read_to_string(&box_env.record).expect("record"),
        "20200101T000000Z oldcommit\n",
        "deployed marker must be restored on rollback"
    );
}

#[test]
fn install_validates_installs_and_reloads_caddyfile_when_packed() {
    let box_env = Sandbox::with_caddy("caddy-healthy");
    let health = HealthServer::start("200 OK");

    let out = box_env.run_install(&health.url, "caddycafe");
    assert!(
        out.status.success(),
        "expected healthy caddy install: stderr={} stdout={}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(std::fs::read_to_string(&box_env.caddyfile).expect("caddy"), "new-caddy\n");
    let caddy_log = std::fs::read_to_string(&box_env.caddy_log).expect("caddy log");
    assert!(
        caddy_log.contains("validate --config") && caddy_log.contains("--adapter caddyfile"),
        "caddy validate missing: {caddy_log}"
    );
    let systemctl_log = std::fs::read_to_string(&box_env.systemctl_log).expect("systemctl log");
    assert!(systemctl_log.contains("reload caddy"), "caddy reload missing: {systemctl_log}");
    let recorded = std::fs::read_to_string(&box_env.record).expect("record");
    assert!(recorded.trim().ends_with(" caddycafe"), "unexpected record: {recorded}");
}

#[test]
fn install_rolls_back_caddyfile_and_deployed_marker_when_unhealthy() {
    let box_env = Sandbox::with_caddy("caddy-rollback");
    let health = HealthServer::start("500 Internal Server Error");

    let out = box_env.run_install(&health.url, "deadcadd");
    assert!(!out.status.success(), "expected unhealthy caddy install to roll back");
    assert_eq!(std::fs::read_to_string(&box_env.caddyfile).expect("caddy"), "old-caddy\n");
    assert_eq!(std::fs::read_to_string(&box_env.record).expect("record"), "20200101T000000Z oldcommit\n");
    assert_eq!(std::fs::read_to_string(box_env.site.join("index.html")).expect("site"), "old-site");
    let systemctl_log = std::fs::read_to_string(&box_env.systemctl_log).expect("systemctl log");
    let reloads = systemctl_log.lines().filter(|line| *line == "reload caddy").count();
    assert!(reloads >= 2, "expected install + rollback reloads, got {reloads}: {systemctl_log}");
}

#[test]
fn install_refuses_invalid_caddyfile_before_swapping_live_files() {
    let box_env = Sandbox::with_caddy("caddy-invalid");
    // Replace the caddy shim with one that fails validate.
    write_executable(&box_env.shim_bin.join("caddy"), "#!/bin/sh\necho 'bad config' >&2\nexit 1\n");
    let health = HealthServer::start("200 OK");

    let out = box_env.run_install(&health.url, "badcfg01");
    assert!(!out.status.success(), "expected caddy validate failure to abort");
    assert_eq!(std::fs::read_to_string(box_env.site.join("index.html")).expect("site"), "old-site");
    assert_eq!(std::fs::read_to_string(&box_env.caddyfile).expect("caddy"), "old-caddy\n");
    assert_eq!(std::fs::read_to_string(&box_env.record).expect("record"), "20200101T000000Z oldcommit\n");
}

/// Nothing of a refused deploy went out: every live file is as it was.
fn nothing_was_swapped(box_env: &Sandbox) {
    let read = |path: &std::path::Path| std::fs::read_to_string(path).expect("a live file");
    assert_eq!(read(&box_env.bin), "#!/bin/sh\necho old-bin\n");
    assert_eq!(read(&box_env.site.join("index.html")), "old-site");
    assert_eq!(read(&box_env.dash.join("index.html")), "old-dash");
    assert_eq!(read(&box_env.caddyfile), "old-caddy\n");
    assert_eq!(read(&box_env.record), "20200101T000000Z oldcommit\n");
}

/// Caddy 2.7 knows no `fallback_policy`, and would demand a PROXY header of every connection without it.
#[test]
fn install_refuses_a_caddy_too_old_for_the_caddyfile_and_says_so() {
    for (said, why) in [
        ("v2.7.6 h1:w0NymbG2m9PcvKWsrXO6EEkY9Ru4FJK8uQbYcev1p3A=", "2.8.0"),
        ("2.6.2", "2.8.0"),
        ("(devel)", "says no version"),
    ] {
        let box_env = Sandbox::with_caddy("caddy-old");
        write_executable(
            &box_env.shim_bin.join("caddy"),
            &format!("#!/bin/sh\nif [ \"$1\" = version ]; then echo '{said}'; fi\nexit 0\n"),
        );
        let health = HealthServer::start("200 OK");

        let out = box_env.run_install(&health.url, "oldcaddy");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "a deploy went out on Caddy {said}");
        assert!(
            stderr.contains(why) && stderr.contains(said) && stderr.contains("nothing"),
            "{said}: {stderr}"
        );
        nothing_was_swapped(&box_env);
        assert!(!box_env.systemctl_log.exists(), "nothing is reloaded or restarted for {said}");
    }
}

#[test]
fn install_keeps_what_runs_when_caddy_refuses_the_reload() {
    let box_env = Sandbox::with_caddy("caddy-reload");
    let log = box_env.systemctl_log.display();
    // As Caddy does: the file it is running is taken, the new one is not.
    let live = box_env.caddyfile.display();
    write_executable(
        &box_env.shim_bin.join("systemctl"),
        &format!(
            "#!/bin/sh\necho \"$*\" >> '{log}'\nif [ \"$1\" = reload ]; then exec grep -q old-caddy '{live}'; fi\nexit 0\n"
        ),
    );
    let health = HealthServer::start("200 OK");

    let out = box_env.run_install(&health.url, "norelod1");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "a deploy whose Caddyfile was not taken is no deploy");
    assert!(stderr.contains("did not take the new Caddyfile"), "{stderr}");
    nothing_was_swapped(&box_env);
    let asked = std::fs::read_to_string(&box_env.systemctl_log).expect("systemctl log");
    assert_eq!(asked, "reload caddy\nreload caddy\n", "the new file, then the one that ran");
}
