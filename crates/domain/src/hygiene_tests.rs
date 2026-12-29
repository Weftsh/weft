use proptest::prelude::*;

use super::*;
use crate::{Percent, Timestamp};

/// A server every check was read on, and found well.
fn well() -> ServerHygiene {
    ServerHygiene {
        server: ServerId::parse("srv_a").unwrap(),
        at: Timestamp::from_millis(1),
        security_updates_pending: Some(0),
        updates_pending: Some(3),
        reboot_required: false,
        unattended_upgrades: UnattendedStanding::Active,
        ssh_password_auth: Some(false),
        ssh_guard: None,
        firewall_active: Some(true),
        tls_cert_expires_in_days: None,
        disk: None,
        agent_version: Some("0.1.9".into()),
        runtime_version: None,
        target_version: Some("0.1.9".into()),
        version_drift: false,
        cve_summary: None,
    }
}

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
        ssh_guard: None,
        firewall_active: Some(true),
        tls_cert_expires_in_days: Some(60),
        disk: None,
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
        ssh_guard: None,
        firewall_active: Some(true),
        tls_cert_expires_in_days: Some(60),
        disk: None,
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
        ssh_guard: None,
        firewall_active: None,
        tls_cert_expires_in_days: None,
        disk: None,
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
        ssh_guard: None,
        firewall_active: None,
        tls_cert_expires_in_days: None,
        disk: None,
        agent_version: Some("0.1.9".into()),
        runtime_version: Some("0.1.9".into()),
        target_version: Some("0.1.9".into()),
        version_drift: false,
        cve_summary: Some(CveSummary { source: "none".into(), findings: 0, note: Some("optional".into()) }),
    };
    assert_eq!(hygiene.standing(), HygieneStanding::Unknown);
}

#[test]
fn standing_is_unknown_when_patch_status_was_not_learned() {
    // Debian has no update-notifier: all else on the server is well, and nobody knows what waits to be patched.
    let debian = ServerHygiene { security_updates_pending: None, updates_pending: None, ..well() };
    assert_eq!(debian.standing(), HygieneStanding::Unknown);
}

#[test]
fn a_valid_certificate_alone_does_not_make_a_server_ok() {
    let hygiene = ServerHygiene {
        security_updates_pending: None,
        updates_pending: None,
        unattended_upgrades: UnattendedStanding::Unknown,
        ssh_password_auth: None,
        firewall_active: None,
        tls_cert_expires_in_days: Some(60),
        ..well()
    };
    assert_eq!(hygiene.standing(), HygieneStanding::Unknown);
}

#[test]
fn a_server_read_whole_and_found_well_is_ok_with_no_certificate_and_ordinary_updates_waiting() {
    assert_eq!(well().standing(), HygieneStanding::Ok);
}

#[test]
fn what_needs_attention_is_said_even_when_other_checks_are_not_known() {
    let hygiene = ServerHygiene { security_updates_pending: None, ssh_password_auth: Some(true), ..well() };
    assert_eq!(hygiene.standing(), HygieneStanding::Attention);
    // The files say what is configured, never whether it is running.
    let open = ServerHygiene { firewall_active: Some(false), ..hygiene };
    assert_eq!(open.summary(), "SSH passwords on, no firewall configured (patch status not known)");
}

#[test]
fn a_disk_near_its_floor_needs_attention_and_the_summary_says_how_full_it_is() {
    let at = |space, files| ServerHygiene {
        disk: Some(DiskUse {
            space_used_percent: Percent::new(space),
            files_used_percent: Some(Percent::new(files)),
            keeps_free_percent: Percent::new(10),
        }),
        ..well()
    };
    assert_eq!(
        (at(79, 89).standing(), at(79, 89).summary()),
        (HygieneStanding::Ok, "0 security updates".into())
    );
    assert_eq!(at(80, 7).standing(), HygieneStanding::Attention);
    assert_eq!(at(84, 7).summary(), "0 security updates, disk 84% full");
    assert_eq!(at(43, 91).summary(), "0 security updates, 91% of the disk's inodes used");
}

#[test]
fn passwords_on_say_whether_guessing_is_blocked_only_where_it_is_not() {
    let with = |ssh_guard| {
        let open = ServerHygiene { ssh_password_auth: Some(true), ssh_guard, ..well() };
        (open.standing(), open.summary())
    };
    let attention = |said: &str| (HygieneStanding::Attention, format!("0 security updates, {said}"));
    let guard = |on| Some(SshGuard { on, blocked: 0 });
    assert_eq!(with(guard(false)), attention("SSH passwords on, guessing not blocked by Weft"));
    assert_eq!(with(guard(true)), attention("SSH passwords on"));
    assert_eq!(with(None), attention("SSH passwords on"));
}

prop_compose! {
    /// Any report at all, each check read or not. Built field by field with no `..`, so a check added to the report
    /// must be given a value here, and the promise below then holds it too.
    fn any_report()(
        counts in (proptest::option::of(0u32..3), proptest::option::of(0u32..3)),
        flags in (any::<bool>(), any::<bool>()),
        unattended in 0u8..3,
        ssh in any::<Option<bool>>(),
        guard in any::<Option<(bool, u64)>>(),
        firewall in any::<Option<bool>>(),
        tls in proptest::option::of(-5i64..90),
        cve in proptest::option::of((any::<bool>(), 0u32..3)),
        disk in proptest::option::of((0u64..120, proptest::option::of(0u64..120), 1u64..51)),
    ) -> ServerHygiene {
        ServerHygiene {
            server: ServerId::parse("srv_a").unwrap(),
            at: Timestamp::from_millis(1),
            security_updates_pending: counts.0,
            updates_pending: counts.1,
            reboot_required: flags.0,
            unattended_upgrades: match unattended {
                0 => UnattendedStanding::Active,
                1 => UnattendedStanding::Inactive,
                _ => UnattendedStanding::Unknown,
            },
            ssh_password_auth: ssh,
            ssh_guard: guard.map(|(on, blocked)| SshGuard { on, blocked }),
            firewall_active: firewall,
            tls_cert_expires_in_days: tls,
            disk: disk.map(|(space, files, keeps)| DiskUse {
                space_used_percent: Percent::new(space),
                files_used_percent: files.map(Percent::new),
                keeps_free_percent: Percent::new(keeps),
            }),
            agent_version: None,
            runtime_version: None,
            target_version: None,
            version_drift: flags.1,
            cve_summary: cve.map(|(ran, findings)| CveSummary {
                source: if ran { "osv" } else { "none" }.into(),
                findings,
                note: None,
            }),
        }
    }
}

proptest! {
    /// `ok` is a claim about a server, so it takes an answer to every check it rests on, each a good one.
    #[test]
    fn never_says_ok_while_a_check_is_unknown(report in any_report()) {
        let read_whole = report.security_updates_pending.is_some()
            && report.unattended_upgrades != UnattendedStanding::Unknown
            && report.ssh_password_auth.is_some()
            && report.firewall_active.is_some();
        prop_assert!(report.standing() != HygieneStanding::Ok || read_whole, "{report:?}");
    }

    /// An older agent says nothing of its disk: with it left out, no check is unknown that was not, and a disk with room
    /// changes nothing.
    #[test]
    fn a_disk_left_out_or_with_room_changes_nothing_else(report in any_report()) {
        let without = ServerHygiene { disk: None, ..report.clone() };
        prop_assert_eq!(without.unknown(), report.unknown());
        if report.disk.is_none_or(|disk| disk.attention().is_empty()) {
            prop_assert_eq!((without.standing(), without.summary()), (report.standing(), report.summary()));
        } else {
            prop_assert_eq!(report.standing(), HygieneStanding::Attention);
        }
    }

    /// Guessing matters only where a password is taken: with them off or not known, the guard on, off or silent changes
    /// nothing, and silent it is never a check left unanswered.
    #[test]
    fn the_guard_changes_nothing_but_what_is_said_of_passwords_that_are_on(report in any_report()) {
        let without = ServerHygiene { ssh_guard: None, ..report.clone() };
        prop_assert_eq!((without.standing(), without.unknown()), (report.standing(), report.unknown()));
        if report.ssh_password_auth != Some(true) {
            prop_assert_eq!(without.summary(), report.summary());
        }
    }
}
