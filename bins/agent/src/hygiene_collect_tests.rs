use super::*;
use weft_domain::{SECURITY_UPDATES, SSH_BY_KEY, lockdown_rules};
use weft_testkit::TempDir;

#[test]
fn tls_days_reads_router_cert_files() {
    let dir = TempDir::new("hygiene-certs");
    let certs = dir.path().join("certs");
    std::fs::create_dir_all(&certs).unwrap();
    let now = Timestamp::from_millis(1_000_000_000_000);
    let soon = now.as_millis() + 3 * 86_400_000;
    let later = now.as_millis() + 30 * 86_400_000;
    std::fs::write(
        certs.join("a.json"),
        serde_json::json!({ "chain_pem": "", "key_pem": "", "not_after": soon }).to_string(),
    )
    .unwrap();
    std::fs::write(
        certs.join("b.json"),
        serde_json::json!({ "chain_pem": "", "key_pem": "", "not_after": later }).to_string(),
    )
    .unwrap();
    assert_eq!(tls_days(dir.path(), now), Some(3));
}

#[test]
fn collect_never_panics_without_host_tools() {
    let dir = TempDir::new("hygiene-collect");
    let payload = collect(dir.path(), Timestamp::from_millis(1));
    assert_eq!(payload.agent_version.as_deref(), Some(VERSION));
    assert!(payload.cve_summary.is_some());
}

#[test]
fn collect_is_file_only_and_finishes_immediately() {
    let dir = TempDir::new("hygiene-fast");
    let started = std::time::Instant::now();
    let _ = collect(dir.path(), Timestamp::from_millis(1));
    assert!(
        started.elapsed() < std::time::Duration::from_millis(200),
        "file-only collect must not stall house-keeping"
    );
}

/// Materialises Weft lockdown files beside conflicting provider defaults and proves the collector reports
/// the locked-down posture (decision 0108 / 0212).
#[test]
fn collect_from_prefers_weft_lockdown_over_provider_defaults() {
    let host = TempDir::new("hygiene-lockdown-host");
    let data = TempDir::new("hygiene-lockdown-data");
    let root = host.path();

    std::fs::create_dir_all(root.join("etc/ssh/sshd_config.d")).unwrap();
    std::fs::create_dir_all(root.join("etc/apt/apt.conf.d")).unwrap();
    std::fs::create_dir_all(root.join("etc/ufw")).unwrap();
    std::fs::create_dir_all(root.join("etc/weft")).unwrap();

    // Provider defaults that would look bad if read first / alone.
    std::fs::write(root.join("etc/ssh/sshd_config.d/50-cloud-init.conf"), "PasswordAuthentication yes\n")
        .unwrap();
    std::fs::write(root.join("etc/ufw/ufw.conf"), "ENABLED=no\n").unwrap();
    std::fs::write(
        root.join("etc/apt/apt.conf.d/20auto-upgrades"),
        "APT::Periodic::Unattended-Upgrade \"0\";\n",
    )
    .unwrap();

    // Weft lockdown (decision 0108): lexical first for sshd, last for apt, own nftables table.
    std::fs::write(root.join("etc/ssh/sshd_config.d/00-weft.conf"), SSH_BY_KEY).unwrap();
    std::fs::write(root.join("etc/apt/apt.conf.d/52weft-upgrades"), SECURITY_UPDATES).unwrap();
    let rules = lockdown_rules(LOCKDOWN_TABLE, "80", "443");
    std::fs::write(root.join("etc/weft/firewall.nft"), rules).unwrap();

    let payload = collect_from(root, data.path(), Timestamp::from_millis(1));
    assert_eq!(payload.ssh_password_auth, Some(false), "00-weft.conf must win over cloud-init");
    assert_eq!(payload.firewall_active, Some(true), "weft_lockdown nftables is active");
    assert_eq!(
        payload.unattended_upgrades.as_str(),
        "active",
        "52weft-upgrades must override 20auto-upgrades"
    );
    assert!(!payload.reboot_required);
}
