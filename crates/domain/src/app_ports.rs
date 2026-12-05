//! The ports a server's apps listen on, and the rules that keep them closed to everyone but the server itself
//! (decision 0076).
//!
//! Apps share the server's network, and most listen on every address it has: Node's `listen(port)`, Next.js's
//! `next start`. Without these rules, a request from anywhere to the server's own address on an app's port
//! would reach the app around the router: a protected preview without signing in, a production without its
//! firewall. Only the router (on `127.0.0.1`) and the agent ever need to reach an app, so the rules drop every
//! packet for these ports whose destination is not loopback.

/// The ports apps are given, both ends included: Weft's own, closed to the outside.
pub const APP_PORTS: (u16, u16) = (20_000, 29_999);

/// The nftables table the rules live in, which holds nothing of anyone else's.
pub const FIREWALL_TABLE: &str = "weft";

/// The nftables rules for `table`, replacing whatever it held: loaded again as they are, they leave the same
/// rules, once. Every other table is left as it is. Replies to the server's own connections are let through
/// first, so a server whose kernel hands out these ports for its outgoing connections still gets its answers:
/// a connection from outside never gets that far, because its first packet is dropped.
pub fn firewall_rules(table: &str) -> String {
    let (low, high) = APP_PORTS;
    format!(
        "table inet {table}\n\
         delete table inet {table}\n\
         table inet {table} {{\n\
         \tchain input {{\n\
         \t\ttype filter hook input priority filter; policy accept;\n\
         \t\tct state established,related accept\n\
         \t\ttcp dport {low}-{high} ip daddr != 127.0.0.0/8 drop\n\
         \t\ttcp dport {low}-{high} ip6 daddr != ::1 drop\n\
         \t}}\n\
         }}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_the_app_ports_for_every_destination_but_loopback() {
        let rules = firewall_rules(FIREWALL_TABLE);
        assert!(rules.contains("tcp dport 20000-29999 ip daddr != 127.0.0.0/8 drop"), "{rules}");
        assert!(rules.contains("tcp dport 20000-29999 ip6 daddr != ::1 drop"), "{rules}");
        assert!(rules.contains("policy accept"), "only Weft's ports are dropped: {rules}");
        let replies = rules.find("ct state established,related accept").expect("replies let through");
        assert!(replies < rules.find("drop").expect("a drop"), "before anything is dropped: {rules}");
    }

    #[test]
    fn replaces_its_own_table_alone() {
        let rules = firewall_rules("weft_test");
        let tables: Vec<&str> = rules.lines().filter(|line| line.contains("table")).collect();
        assert_eq!(
            tables,
            ["table inet weft_test", "delete table inet weft_test", "table inet weft_test {"],
            "declared, emptied and written again, so loading it twice leaves one set of rules"
        );
    }
}
