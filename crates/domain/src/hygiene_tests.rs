use super::*;
use crate::Timestamp;

#[test]
fn standing_is_attention_when_security_updates_pending() {
    let hygiene = ServerHygiene {
        server: ServerId::parse("srv_a").unwrap(),
        at: Timestamp::from_millis(1),
        security_updates_pending: Some(2),
        updates_pending: Some(5),
        reboot_required: false,
        unattended_upgrades: UnattendedStanding::Active,
        ssh_password_auth: Some(false),
        firewall_active: Some(true),
        tls_cert_expires_in_days: Some(60),
        agent_version: Some("0.1.9".into()),
        runtime_version: Some("0.1.9".into()),
        target_version: Some("0.1.9".into()),
        version_drift: false,
        cve_summary: None,
    };
    assert_eq!(hygiene.standing(), HygieneStanding::Attention);
}

#[test]
fn standing_is_ok_when_checks_are_clean() {
    let hygiene = ServerHygiene {
        server: ServerId::parse("srv_a").unwrap(),
        at: Timestamp::from_millis(1),
        security_updates_pending: Some(0),
        updates_pending: Some(0),
        reboot_required: false,
        unattended_upgrades: UnattendedStanding::Active,
        ssh_password_auth: Some(false),
        firewall_active: Some(true),
        tls_cert_expires_in_days: Some(60),
        agent_version: Some("0.1.9".into()),
        runtime_version: Some("0.1.9".into()),
        target_version: Some("0.1.9".into()),
        version_drift: false,
        cve_summary: None,
    };
    assert_eq!(hygiene.standing(), HygieneStanding::Ok);
}

#[test]
fn with_target_marks_version_drift() {
    let hygiene = ServerHygiene {
        server: ServerId::parse("srv_a").unwrap(),
        at: Timestamp::from_millis(1),
        security_updates_pending: None,
        updates_pending: None,
        reboot_required: false,
        unattended_upgrades: UnattendedStanding::Unknown,
        ssh_password_auth: None,
        firewall_active: None,
        tls_cert_expires_in_days: None,
        agent_version: Some("0.1.8".into()),
        runtime_version: Some("0.1.8".into()),
        target_version: None,
        version_drift: false,
        cve_summary: None,
    }
    .with_target("0.1.9");
    assert!(hygiene.version_drift);
    assert_eq!(hygiene.target_version.as_deref(), Some("0.1.9"));
}

#[test]
fn versions_differ_ignores_leading_v() {
    assert!(!ServerHygiene::versions_differ("v0.1.9", "0.1.9"));
    assert!(ServerHygiene::versions_differ("0.1.8", "0.1.9"));
}

#[test]
fn standing_is_unknown_when_only_agent_version_and_none_cve() {
    let hygiene = ServerHygiene {
        server: ServerId::parse("srv_a").unwrap(),
        at: Timestamp::from_millis(1),
        security_updates_pending: None,
        updates_pending: None,
        reboot_required: false,
        unattended_upgrades: UnattendedStanding::Unknown,
        ssh_password_auth: None,
        firewall_active: None,
        tls_cert_expires_in_days: None,
        agent_version: Some("0.1.9".into()),
        runtime_version: Some("0.1.9".into()),
        target_version: Some("0.1.9".into()),
        version_drift: false,
        cve_summary: Some(CveSummary { source: "none".into(), findings: 0, note: Some("optional".into()) }),
    };
    assert_eq!(hygiene.standing(), HygieneStanding::Unknown);
}
