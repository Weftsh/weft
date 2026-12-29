use std::time::{Duration, SystemTime};

use super::*;
use weft_domain::{SECURITY_UPDATES, SSH_BY_KEY, lockdown_rules};
use weft_testkit::TempDir;

/// Ubuntu's `/etc/ssh/sshd_config`, less its comments.
const SSHD_CONFIG: &str = "\
Include /etc/ssh/sshd_config.d/*.conf
KbdInteractiveAuthentication no
UsePAM yes
X11Forwarding yes
Subsystem sftp /usr/lib/openssh/sftp-server
";

/// An Ubuntu server's files, as its packages leave them and `apt update` last did, an hour ago: every check on it
/// can be read, and is well. A test spoils one.
struct Ubuntu {
    root: TempDir,
    data: TempDir,
    now: Timestamp,
}

impl Ubuntu {
    fn new(name: &str) -> Self {
        let millis = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis();
        let host = Self {
            root: TempDir::new(&format!("hygiene-{name}-host")),
            data: TempDir::new(&format!("hygiene-{name}-data")),
            now: Timestamp::from_millis(u64::try_from(millis).unwrap()),
        };
        host.write("etc/ssh/sshd_config", SSHD_CONFIG);
        host.write("etc/ssh/sshd_config.d/60-cloudimg-settings.conf", "PasswordAuthentication no\n");
        host.write(
            "etc/apt/apt.conf.d/20auto-upgrades",
            "APT::Periodic::Update-Package-Lists \"1\";\nAPT::Periodic::Unattended-Upgrade \"1\";\n",
        );
        host.write("usr/bin/unattended-upgrade", "");
        host.link(
            "etc/systemd/system/timers.target.wants/apt-daily-upgrade.timer",
            "/usr/lib/systemd/system/apt-daily-upgrade.timer",
        );
        host.write("etc/ufw/ufw.conf", "ENABLED=yes\nLOGLEVEL=low\n");
        host.write(
            "var/lib/update-notifier/updates-available",
            "\nExpanded Security Maintenance for Applications is not enabled.\n\n\
             3 updates can be applied immediately.\n\
             To see these additional updates run: apt list --upgradable\n\n",
        );
        host.write("var/lib/apt/periodic/update-success-stamp", "");
        host.lists_read(Duration::from_secs(60 * 60));
        host
    }

    fn write(&self, path: &str, text: impl AsRef<[u8]>) {
        let path = self.root.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn link(&self, path: &str, to: &str) {
        let path = self.root.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let _ = std::fs::remove_file(&path);
        std::os::unix::fs::symlink(to, path).unwrap();
    }

    /// A file nobody can read, root (which these tests may be) neither: a link that leads to itself.
    fn unreadable(&self, path: &str) {
        self.link(path, Path::new(path).file_name().unwrap().to_str().unwrap());
    }

    fn remove(&self, path: &str) {
        std::fs::remove_file(self.root.path().join(path)).unwrap();
    }

    /// apt last read every package list this long ago.
    fn lists_read(&self, ago: Duration) {
        let stamp = self.root.path().join("var/lib/apt/periodic/update-success-stamp");
        std::fs::File::open(stamp).unwrap().set_modified(SystemTime::now() - ago).unwrap();
    }

    fn collect(&self) -> HygienePayload {
        collect_from(self.root.path(), self.data.path(), &[], None, self.now)
    }

    fn upgrades(&self) -> String {
        self.collect().unattended_upgrades
    }
}

#[test]
fn every_check_on_a_well_kept_ubuntu_server_is_read_and_is_well() {
    let read = Ubuntu::new("well").collect();
    assert_eq!((read.updates_pending, read.security_updates_pending), (Some(3), Some(0)));
    assert_eq!((read.ssh_password_auth, read.firewall_active), (Some(false), Some(true)));
    assert_eq!((read.unattended_upgrades.as_str(), read.reboot_required), ("active", false));
}

#[test]
fn an_sshd_drop_in_it_cannot_read_leaves_password_sign_in_unknown() {
    let host = Ubuntu::new("shut-drop-in");
    // cloud-init writes its own for root alone (0600); it says yes where the provider asked for passwords, and comes
    // before the image's no.
    host.unreadable("etc/ssh/sshd_config.d/50-cloud-init.conf");
    assert_eq!(host.collect().ssh_password_auth, None);
    // Weft's own comes before either, and what it says stands.
    host.write("etc/ssh/sshd_config.d/00-weft.conf", SSH_BY_KEY);
    assert_eq!(host.collect().ssh_password_auth, Some(false));
}

#[test]
fn sshd_with_nothing_set_allows_passwords() {
    let host = Ubuntu::new("sshd-default");
    host.remove("etc/ssh/sshd_config.d/60-cloudimg-settings.conf");
    assert_eq!(host.collect().ssh_password_auth, Some(true));
}

#[test]
fn a_drop_in_the_main_file_does_not_include_is_not_read() {
    let host = Ubuntu::new("no-include");
    host.write("etc/ssh/sshd_config", SSHD_CONFIG.replace("Include", "#Include"));
    assert_eq!(host.collect().ssh_password_auth, Some(true));
}

#[test]
fn passwords_allowed_in_a_match_block_are_not_reported_off() {
    let host = Ubuntu::new("match");
    host.write(
        "etc/ssh/sshd_config",
        format!("{SSHD_CONFIG}Match User deploy\n    PasswordAuthentication yes\n"),
    );
    assert_eq!(host.collect().ssh_password_auth, Some(true));
}

#[test]
fn patch_counts_from_before_the_last_good_apt_update_are_unknown() {
    let host = Ubuntu::new("stale-lists");
    host.lists_read(Duration::from_secs(4 * 24 * 60 * 60));
    // Installing a package writes the counts again, from the same old lists: their own file is new.
    host.write("var/lib/update-notifier/updates-available", "0 updates can be applied immediately.\n");
    let read = host.collect();
    assert_eq!((read.updates_pending, read.security_updates_pending), (None, None));
    host.remove("var/lib/apt/periodic/update-success-stamp");
    assert_eq!(host.collect().security_updates_pending, None, "apt never read its lists");
}

#[test]
fn patch_counts_from_a_weekend_without_a_network_still_count() {
    let host = Ubuntu::new("weekend");
    host.lists_read(Duration::from_secs(60 * 60 * 60));
    assert_eq!(host.collect().security_updates_pending, Some(0));
}

#[test]
fn a_config_file_apt_ignores_does_not_turn_upgrades_on() {
    let host = Ubuntu::new("ucf-dist");
    host.write("etc/apt/apt.conf.d/20auto-upgrades", "APT::Periodic::Unattended-Upgrade \"0\";\n");
    host.write("etc/apt/apt.conf.d/20auto-upgrades.ucf-dist", "APT::Periodic::Unattended-Upgrade \"1\";\n");
    assert_eq!(host.upgrades(), "inactive");
}

#[test]
fn periodic_enable_zero_is_inactive() {
    let host = Ubuntu::new("enable-zero");
    host.write("etc/apt/apt.conf.d/99off", "APT::Periodic::Enable \"0\";\n");
    assert_eq!(host.upgrades(), "inactive");
}

#[test]
fn upgrades_are_inactive_without_the_program_that_makes_them() {
    let host = Ubuntu::new("no-program");
    // Removing the package leaves its config behind.
    host.remove("usr/bin/unattended-upgrade");
    assert_eq!(host.upgrades(), "inactive");
}

#[test]
fn upgrades_are_inactive_while_their_timer_is_masked_or_disabled() {
    let host = Ubuntu::new("timer");
    host.link("etc/systemd/system/apt-daily-upgrade.timer", "/dev/null");
    assert_eq!(host.upgrades(), "inactive", "masked");
    host.remove("etc/systemd/system/apt-daily-upgrade.timer");
    assert_eq!(host.upgrades(), "active");
    host.remove("etc/systemd/system/timers.target.wants/apt-daily-upgrade.timer");
    assert_eq!(host.upgrades(), "inactive", "disabled");
}

#[test]
fn an_apt_config_it_cannot_read_leaves_upgrades_unknown() {
    let host = Ubuntu::new("shut-apt");
    host.unreadable("etc/apt/apt.conf.d/90proxy");
    assert_eq!(host.upgrades(), "unknown");
}

#[test]
fn says_whether_ssh_guessing_is_blocked_only_while_the_guards_report_holds() {
    const REPORT: &str = "run/weft-runtime/ssh-guard.json";
    let host = Ubuntu::new("ssh-guard");
    assert_eq!(host.collect().ssh_guard, None, "no such file");
    let written = |on: bool, blocked: u64, ago: u64| {
        let written_at = host.now.as_millis() - ago;
        let report = serde_json::json!({ "on": on, "blocked": blocked, "written_at": written_at });
        host.write(REPORT, report.to_string());
        host.collect().ssh_guard.map(|guard| (guard.on, guard.blocked))
    };
    const FIVE_MINUTES: u64 = 5 * 60_000;
    assert_eq!(written(true, 3, FIVE_MINUTES), Some((true, 3)));
    assert_eq!(written(false, 0, 0), Some((false, 0)));
    assert_eq!(written(true, 3, FIVE_MINUTES + 1), None, "older than five minutes");
    host.write(REPORT, "{");
    assert_eq!(host.collect().ssh_guard, None, "no such report");
    host.unreadable(REPORT);
    assert_eq!(host.collect().ssh_guard, None, "unreadable");
}

const DAY: u64 = 86_400_000;

/// Certificates as the router keeps them, each named by its file with the days it has left.
fn kept(name: &str, certs: &[(&str, u64)]) -> (TempDir, Timestamp) {
    let (dir, now) = (TempDir::new(name), Timestamp::from_millis(1_000_000_000_000));
    std::fs::create_dir_all(dir.path().join("certs")).unwrap();
    for (host, days) in certs {
        let not_after = now.as_millis() + days * DAY;
        let kept = serde_json::json!({ "chain_pem": "", "key_pem": "", "not_after": not_after }).to_string();
        std::fs::write(dir.path().join("certs").join(format!("{host}.json")), kept).unwrap();
    }
    (dir, now)
}

fn names(hosts: &[&str]) -> Vec<String> {
    hosts.iter().map(|&host| host.to_owned()).collect()
}

#[test]
fn tls_days_reads_router_cert_files() {
    let (dir, now) = kept("hygiene-certs", &[("a", 3), ("b", 30)]);
    assert_eq!(tls_days(dir.path(), &names(&["a", "b"]), now), Some(3));
}

/// The router keeps a certificate's file when its host is gone, and renews no host it does not answer for: a preview
/// closed weeks ago read as a certificate running out, and then as one that had, for as long as the server lived.
#[test]
fn a_certificate_of_a_name_no_longer_served_is_not_the_servers() {
    let (dir, now) = kept("hygiene-certs-gone", &[("old-branch.weft.run", 1), ("shop.example.com", 60)]);
    assert_eq!(tls_days(dir.path(), &names(&["shop.example.com"]), now), Some(60));
    assert_eq!(tls_days(dir.path(), &[], now), None, "nothing is served");
}

#[test]
fn a_name_a_wildcard_covers_is_served_with_the_later_of_the_two() {
    let served = names(&["shop-main.weft.run"]);
    let (dir, now) = kept("hygiene-certs-wild", &[("shop-main.weft.run", 1), ("_.weft.run", 50)]);
    assert_eq!(
        tls_days(dir.path(), &served, now),
        Some(50),
        "it is not renewed while the wildcard covers it"
    );
    let (dir, now) = kept("hygiene-certs-wild-ending", &[("_.weft.run", 5)]);
    assert_eq!(tls_days(dir.path(), &served, now), Some(5));
}

#[test]
fn a_certificate_that_cannot_be_read_leaves_only_one_that_is_ending_to_say() {
    let served = names(&["a.example.com", "b.example.com"]);
    let (dir, now) = kept("hygiene-certs-shut", &[("a.example.com", 60), ("b.example.com", 60)]);
    std::fs::write(dir.path().join("certs/b.example.com.json"), "{").unwrap();
    assert_eq!(tls_days(dir.path(), &served, now), None, "the other may end sooner");
    let (dir, now) = kept("hygiene-certs-shut-ending", &[("a.example.com", 3), ("b.example.com", 60)]);
    std::fs::write(dir.path().join("certs/b.example.com.json"), "{").unwrap();
    assert_eq!(tls_days(dir.path(), &served, now), Some(3));
}

#[test]
fn collect_never_panics_without_host_tools() {
    let dir = TempDir::new("hygiene-collect");
    let payload = collect(dir.path(), &[], None, Timestamp::from_millis(1));
    assert_eq!(payload.agent_version.as_deref(), Some(VERSION));
    assert!(payload.cve_summary.is_some());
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
    // What the packages these settings are for leave: sshd reads its drop-ins from its own config, and apt's timer
    // runs the program.
    std::fs::create_dir_all(root.join("etc/systemd/system/timers.target.wants")).unwrap();
    std::fs::create_dir_all(root.join("usr/bin")).unwrap();
    std::fs::write(root.join("etc/ssh/sshd_config"), SSHD_CONFIG).unwrap();
    std::fs::write(root.join("usr/bin/unattended-upgrade"), "").unwrap();
    std::os::unix::fs::symlink(
        "/usr/lib/systemd/system/apt-daily-upgrade.timer",
        root.join("etc/systemd/system/timers.target.wants/apt-daily-upgrade.timer"),
    )
    .unwrap();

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

    let payload = collect_from(root, data.path(), &[], None, Timestamp::from_millis(1));
    assert_eq!(payload.ssh_password_auth, Some(false), "00-weft.conf must win over cloud-init");
    assert_eq!(payload.firewall_active, Some(true), "weft_lockdown nftables is active");
    assert_eq!(
        payload.unattended_upgrades.as_str(),
        "active",
        "52weft-upgrades must override 20auto-upgrades"
    );
    assert!(!payload.reboot_required);
}
