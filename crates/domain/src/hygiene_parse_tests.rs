use super::*;
use crate::Timestamp;
use crate::hygiene::UnattendedStanding;

#[test]
fn apt_check_reads_updates_and_security() {
    assert_eq!(apt_check("12;3\n"), Some((12, 3)));
    assert_eq!(apt_check("0;0"), Some((0, 0)));
    assert_eq!(apt_check("not a count"), None);
}

#[test]
fn updates_available_reads_ubuntu_notifier_text() {
    let text = "\n5 updates can be applied immediately.\n2 of these updates are security updates.\n";
    assert_eq!(updates_available(text), Some((5, 2)));
    assert_eq!(updates_available("1 update can be applied immediately.\n"), Some((1, 0)));
}

/// Ubuntu 24.04's own words with Ubuntu Pro not attached: the offer at the end is not an update of this server's.
#[test]
fn counts_standard_security_updates_beside_an_esm_offer() {
    let text = "\
Expanded Security Maintenance for Applications is not enabled.

15 updates can be applied immediately.
12 of these updates are standard security updates.
To see these additional updates run: apt list --upgradable

1 additional security update can be applied with ESM Apps.
Learn more about enabling ESM Apps service at https://ubuntu.com/esm
";
    assert_eq!(updates_available(text), Some((15, 12)));
    let offered_alone = "\
0 updates can be applied immediately.

9 additional security updates can be applied with ESM Infra.
";
    assert_eq!(updates_available(offered_alone), Some((0, 0)));
}

#[test]
fn adds_up_the_security_updates_of_each_place_they_come_from() {
    let text = "\
Expanded Security Maintenance for Infrastructure is enabled.

10 updates can be applied immediately.
2 of these updates are ESM Apps security updates.
1 of these updates is a ESM Infra security update.
4 of these updates are standard security updates.
";
    assert_eq!(updates_available(text), Some((10, 7)));
}

#[test]
fn sshd_password_auth_reads_sshd_t_and_config() {
    assert_eq!(sshd_password_auth("passwordauthentication no\n"), Some(false));
    assert_eq!(sshd_password_auth("PasswordAuthentication yes"), Some(true));
    assert_eq!(sshd_password_auth("PasswordAuthentication=no"), Some(false));
    assert_eq!(sshd_password_auth("# PasswordAuthentication yes\nPermitRootLogin no\n"), None);
    assert_eq!(sshd_password_auth("passwordauthenticationyes"), None);
}

#[test]
fn sshd_password_auth_stops_at_match_block() {
    let text = "\
PasswordAuthentication no
Match User anon
PasswordAuthentication yes
";
    assert_eq!(sshd_password_auth(text), Some(false));
    let only_in_match = "\
PermitRootLogin no
Match Address 10.0.0.0/8
PasswordAuthentication yes
";
    assert_eq!(sshd_password_auth(only_in_match), None);
}

#[test]
fn ufw_active_reads_status_line() {
    assert_eq!(ufw_active("Status: active\n"), Some(true));
    assert_eq!(ufw_active("Status: inactive\n"), Some(false));
    assert_eq!(ufw_active("nothing here"), None);
}

#[test]
fn nft_has_table_finds_named_table() {
    assert!(nft_has_table("table inet weft_lockdown\ntable ip filter\n", "weft_lockdown"));
    assert!(!nft_has_table("table inet filter\n", "weft_lockdown"));
}

#[test]
fn a_comment_naming_the_table_is_not_a_firewall() {
    assert!(!nft_has_table("# table inet weft_lockdown was here\nflush ruleset\n", "weft_lockdown"));
    assert!(nft_has_table("table inet weft_lockdown { # Weft's own\n", "weft_lockdown"));
}

#[test]
fn unattended_standing_from_systemctl_words() {
    assert_eq!(unattended_standing("active\n"), UnattendedStanding::Active);
    assert_eq!(unattended_standing("inactive"), UnattendedStanding::Inactive);
    assert_eq!(unattended_standing(""), UnattendedStanding::Unknown);
}

#[test]
fn unattended_periodic_last_assignment_wins() {
    let text = "\
APT::Periodic::Unattended-Upgrade \"0\";
// later Weft drop-in
APT::Periodic::Unattended-Upgrade \"1\";
";
    assert_eq!(unattended_periodic(text), UnattendedStanding::Active);
    assert_eq!(
        unattended_periodic("APT::Periodic::Unattended-Upgrade \"0\";\n"),
        UnattendedStanding::Inactive
    );
    assert_eq!(unattended_periodic("// nothing\n"), UnattendedStanding::Unknown);
}

#[test]
fn reboot_required_is_the_path_exists_flag() {
    assert!(reboot_required(true));
    assert!(!reboot_required(false));
}

#[test]
fn cert_days_left_counts_whole_days() {
    let now = Timestamp::from_millis(1_000_000_000_000);
    let in_two_days = now.as_millis() + 2 * 86_400_000 + 1_000;
    assert_eq!(cert_days_left(in_two_days, now), 2);
    assert_eq!(cert_days_left(now.as_millis().saturating_sub(86_400_000), now), -1);
}
