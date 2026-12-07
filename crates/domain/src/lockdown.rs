//! What a server Weft creates in a team's cloud is locked down to (decision 0108), beyond what every install does.
//! Nothing reaches it but SSH, by key alone, and its router; the system takes its security updates by itself; and a
//! few of the kernel's settings are kept to their safer side. A server a person connects is theirs to run as they
//! like, and gets none of this.

/// The nftables table that holds a created server's inbound rules, beside the app ports' (`FIREWALL_TABLE`).
pub const LOCKDOWN_TABLE: &str = "weft_lockdown";

/// The inbound rules for `table`, replacing whatever it held. Every packet that arrives is dropped except replies to
/// the server's own connections, its loopback, ICMP (which IPv6 needs to work at all, and IPv4 to find a path's
/// size), the DHCP answers a cloud's network sends, SSH on 22, and the router's HTTP and HTTPS ports: `http` and
/// `https`, as the install script names them (`$http_port`). Loaded again as they are, they leave the same rules,
/// once. Outgoing connections are left alone.
pub fn lockdown_rules(table: &str, http: &str, https: &str) -> String {
    format!(
        "table inet {table}\n\
         delete table inet {table}\n\
         table inet {table} {{\n\
         \tchain input {{\n\
         \t\ttype filter hook input priority filter; policy drop;\n\
         \t\tct state established,related accept\n\
         \t\tct state invalid drop\n\
         \t\tiifname \"lo\" accept\n\
         \t\tmeta l4proto {{ icmp, ipv6-icmp }} accept\n\
         \t\tudp sport 67 udp dport 68 accept\n\
         \t\tudp sport 547 udp dport 546 accept\n\
         \t\ttcp dport {{ 22, {http}, {https} }} accept\n\
         \t}}\n\
         }}\n"
    )
}

/// sshd's settings on a created server, as a drop-in read before any other (`/etc/ssh/sshd_config.d/00-weft.conf`):
/// sshd keeps the first value it reads for each, so a provider's own drop-in that allows passwords does not.
/// Weft gives the server no key: nobody signs in over SSH until the team adds one of theirs at the provider.
pub const SSH_BY_KEY: &str = "\
# Weft made this server (decision 0108): SSH by key alone.
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitEmptyPasswords no
PermitRootLogin prohibit-password
MaxAuthTries 3
X11Forwarding no
AllowAgentForwarding no
AllowTcpForwarding no
";

/// apt's settings on a created server (`/etc/apt/apt.conf.d/52weft-upgrades`, after the package's own): the package
/// lists are read and security updates installed every day, by `unattended-upgrades`, which takes the
/// distribution's security updates alone unless told more. The server is not restarted for them: a new kernel
/// waits for its next restart.
pub const SECURITY_UPDATES: &str = "\
// Weft made this server (decision 0108): security updates, every day, without a restart.
APT::Periodic::Update-Package-Lists \"1\";
APT::Periodic::Unattended-Upgrade \"1\";
APT::Periodic::AutocleanInterval \"7\";
Unattended-Upgrade::Automatic-Reboot \"false\";
";

/// The kernel's settings on a created server (`/etc/sysctl.d/60-weft.conf`): its addresses kept from programs
/// that are not root, no unprivileged eBPF, no ICMP redirects taken or sent, no source-routed packets, and SYN
/// cookies when a flood fills the queue.
pub const KERNEL_SETTINGS: &str = "\
# Weft made this server (decision 0108).
kernel.kptr_restrict = 2
kernel.dmesg_restrict = 1
kernel.unprivileged_bpf_disabled = 1
net.ipv4.conf.all.accept_redirects = 0
net.ipv4.conf.default.accept_redirects = 0
net.ipv6.conf.all.accept_redirects = 0
net.ipv6.conf.default.accept_redirects = 0
net.ipv4.conf.all.send_redirects = 0
net.ipv4.conf.default.send_redirects = 0
net.ipv4.conf.all.accept_source_route = 0
net.ipv6.conf.all.accept_source_route = 0
net.ipv4.tcp_syncookies = 1
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_every_new_connection_but_ssh_and_the_routers_ports() {
        let rules = lockdown_rules(LOCKDOWN_TABLE, "80", "443");
        assert!(rules.contains("policy drop;"), "{rules}");
        assert!(rules.contains("tcp dport { 22, 80, 443 } accept"), "{rules}");
        let accepts: Vec<&str> =
            rules.lines().map(str::trim).filter(|line| line.ends_with("accept")).collect();
        assert_eq!(
            accepts,
            [
                "ct state established,related accept",
                "iifname \"lo\" accept",
                "meta l4proto { icmp, ipv6-icmp } accept",
                "udp sport 67 udp dport 68 accept",
                "udp sport 547 udp dport 546 accept",
                "tcp dport { 22, 80, 443 } accept",
            ],
            "nothing else is let in"
        );
        assert!(!rules.contains("chain output"), "what the server sends is its own: {rules}");
    }

    #[test]
    fn takes_the_routers_ports_as_the_install_script_names_them() {
        let rules = lockdown_rules("t", "$http_port", "$https_port");
        assert!(rules.contains("tcp dport { 22, $http_port, $https_port } accept"), "{rules}");
    }

    #[test]
    fn replaces_its_own_table_alone() {
        let rules = lockdown_rules("weft_test", "80", "443");
        let tables: Vec<&str> = rules.lines().filter(|line| line.contains("table")).collect();
        assert_eq!(tables, ["table inet weft_test", "delete table inet weft_test", "table inet weft_test {"]);
    }

    #[test]
    fn signs_in_over_ssh_by_key_alone() {
        for setting in [
            "PasswordAuthentication no",
            "KbdInteractiveAuthentication no",
            "PermitRootLogin prohibit-password",
        ] {
            assert!(SSH_BY_KEY.lines().any(|line| line == setting), "{setting}");
        }
    }

    #[test]
    fn takes_security_updates_without_restarting_the_server() {
        assert!(SECURITY_UPDATES.contains("APT::Periodic::Unattended-Upgrade \"1\";"));
        assert!(SECURITY_UPDATES.contains("Unattended-Upgrade::Automatic-Reboot \"false\";"));
    }
}
