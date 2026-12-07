//! The part of the install script that locks down a server Weft created (decision 0108): written after the router's
//! ports are chosen, so the firewall lets in the ones it took, and loaded with the app ports' rules by the same unit
//! at every boot. A server a person connects is left as they keep it.

use weft_domain::{KERNEL_SETTINGS, LOCKDOWN_TABLE, SECURITY_UPDATES, SSH_BY_KEY, lockdown_rules};

/// sshd reads its drop-ins in order and keeps the first value of each setting: this one is read first.
pub(crate) const SSH_DROP_IN: &str = "/etc/ssh/sshd_config.d/00-weft.conf";
pub(crate) const APT_SETTINGS: &str = "/etc/apt/apt.conf.d/52weft-upgrades";
pub(crate) const SYSCTL_SETTINGS: &str = "/etc/sysctl.d/60-weft.conf";

/// The section, for a server Weft created; nothing for one a person connected.
pub(crate) fn section(locked_down: bool) -> String {
    if !locked_down {
        return String::new();
    }
    let rules = lockdown_rules(LOCKDOWN_TABLE, "$http_port", "$https_port");
    format!(
        "# Weft made this server (decision 0108): nothing reaches it but SSH, by key alone, and the router; it takes its\n\
         # security updates by itself; and a few of the kernel's settings are kept to their safer side.\n\
         apt-get install -y -qq unattended-upgrades >/dev/null\n\
         cat >> /etc/weft/firewall.nft <<WEFT_LOCKDOWN\n\
         {rules}WEFT_LOCKDOWN\n\
         mkdir -p /etc/ssh/sshd_config.d\n\
         cat > {SSH_DROP_IN} <<'WEFT_SSH'\n\
         {SSH_BY_KEY}WEFT_SSH\n\
         mkdir -p -m 0755 /run/sshd\n\
         if command -v sshd >/dev/null && sshd -t; then\n\
         \x20 systemctl try-reload-or-restart ssh.service >/dev/null 2>&1 || true\n\
         else\n\
         \x20 rm -f {SSH_DROP_IN}\n\
         \x20 echo \"sshd will not take {SSH_DROP_IN}: SSH is left as it was\" >&2\n\
         fi\n\
         cat > {APT_SETTINGS} <<'WEFT_APT'\n\
         {SECURITY_UPDATES}WEFT_APT\n\
         cat > {SYSCTL_SETTINGS} <<'WEFT_SYSCTL'\n\
         {KERNEL_SETTINGS}WEFT_SYSCTL\n\
         sysctl -q -p {SYSCTL_SETTINGS} >/dev/null || echo \"some of {SYSCTL_SETTINGS} did not take\" >&2\n\
         # The first updates now, not at the daily timer's turn: in the background, after everything above is fetched.\n\
         systemctl start --no-block apt-daily.service apt-daily-upgrade.service >/dev/null 2>&1 || true\n"
    )
}
