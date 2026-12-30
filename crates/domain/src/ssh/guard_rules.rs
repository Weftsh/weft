//! The firewall rules of the service that blocks SSH guessing, as nftables text for `nft -f`. They only ever refuse:
//! whatever they do not drop is left to the server's other tables.

use core::net::IpAddr;
use std::collections::BTreeSet;
use std::time::Duration;

use crate::ip_net::rate_key;

/// The nftables table that holds the blocked addresses and what drops them, beside a created server's own
/// (`LOCKDOWN_TABLE`).
pub const SSH_GUARD_TABLE: &str = "weft_ssh_guard";

/// The set of blocked IPv4 addresses, and that of blocked IPv6 /64s.
const IPV4: &str = "blocked4";
const IPV6: &str = "blocked6";

/// The most entries each set holds. nft refuses one more, and those that are there stay.
const MOST_BLOCKED: u32 = 16_384;

/// The packet that opens a connection, and no later one, by its flags alone. What the kernel knows of the connection
/// (`ct state`) is not asked: one it has not followed so far is new to it whichever packet it sees first, also that of
/// somebody signed in since before the table was loaded, and one that the server's other rules have it not follow
/// (`notrack`, SYNPROXY) is never new, so a blocked address would get in.
const OPENS: &str = "tcp flags & (fin | syn | rst | ack) == syn";

/// The table, its two sets and the rules that drop new connections to `ports` from an address in a set. `None` without
/// a port: there is nothing to guard. Loaded again it empties its chain and fills it, and never touches the sets, so
/// whoever is blocked stays blocked. An entry added without a time of its own ends after the set's.
#[must_use]
pub fn guard_rules(ports: &BTreeSet<u16>) -> Option<String> {
    if ports.is_empty() {
        return None;
    }
    let ports = ports.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
    Some(format!(
        "table inet {SSH_GUARD_TABLE} {{\n\
         \tset {IPV4} {{\n\
         \t\ttype ipv4_addr\n\
         \t\tsize {MOST_BLOCKED}\n\
         \t\tflags timeout\n\
         \t\ttimeout 10m\n\
         \t}}\n\
         \tset {IPV6} {{\n\
         \t\ttype ipv6_addr\n\
         \t\tsize {MOST_BLOCKED}\n\
         \t\tflags interval, timeout\n\
         \t\ttimeout 10m\n\
         \t}}\n\
         \tchain input {{\n\
         \t\ttype filter hook input priority filter; policy accept;\n\
         \t}}\n\
         }}\n\
         flush chain inet {SSH_GUARD_TABLE} input\n\
         table inet {SSH_GUARD_TABLE} {{\n\
         \tchain input {{\n\
         \t\ttcp dport {{ {ports} }} {OPENS} ip saddr @{IPV4} drop\n\
         \t\ttcp dport {{ {ports} }} {OPENS} ip6 saddr @{IPV6} drop\n\
         \t}}\n\
         }}\n"
    ))
}

/// Blocks `address` for `lasts` from now, an IPv6 address as its /64, in a table [`guard_rules`] made. Whole seconds,
/// rounded up and at least one: nft reads none as for ever. An address that is blocked already gets the new time: added
/// again it would keep its old one on an older kernel, so it is taken out first, and added before that because taking
/// out what is not there fails.
#[must_use]
pub fn guard_block(address: IpAddr, lasts: Duration) -> String {
    let seconds = lasts.as_millis().div_ceil(1000).max(1);
    let (element, blocked) = element(address);
    format!(
        "add {element} {{ {blocked} timeout {seconds}s }}\n\
         delete {element} {{ {blocked} }}\n\
         add {element} {{ {blocked} timeout {seconds}s }}\n"
    )
}

/// Ends the block of `address` in a table [`guard_rules`] made. One that is not blocked is no error: it is added first,
/// for the reason [`guard_block`] has.
#[must_use]
pub fn guard_unblock(address: IpAddr) -> String {
    let (element, blocked) = element(address);
    format!("add {element} {{ {blocked} timeout 1s }}\ndelete {element} {{ {blocked} }}\n")
}

/// Ends every block in a table [`guard_rules`] made, and leaves its rules. For a run of nft by itself: in one with
/// [`guard_block`] or [`guard_unblock`] of an IPv6 /64 that was blocked before, the kernel refuses it all.
#[must_use]
pub fn guard_unblock_all() -> String {
    format!("flush set inet {SSH_GUARD_TABLE} {IPV4}\nflush set inet {SSH_GUARD_TABLE} {IPV6}\n")
}

/// What nft calls an entry of the set `address` belongs in, and the address as that set holds it.
fn element(address: IpAddr) -> (String, String) {
    let (set, blocked) = match rate_key(address) {
        IpAddr::V4(v4) => (IPV4, v4.to_string()),
        IpAddr::V6(v6) => (IPV6, format!("{v6}/64")),
    };
    (format!("element inet {SSH_GUARD_TABLE} {set}"), blocked)
}

/// Removes the table and with it every block. Where there is none it is made first, so removing it does not fail.
#[must_use]
pub fn guard_removal() -> String {
    format!("table inet {SSH_GUARD_TABLE}\ndelete table inet {SSH_GUARD_TABLE}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(ports: &[u16]) -> String {
        guard_rules(&ports.iter().copied().collect()).unwrap()
    }

    /// The lines of `text` that hold `word`, without their indent.
    fn lines<'a>(text: &'a str, word: &str) -> Vec<&'a str> {
        text.lines().map(str::trim).filter(|line| line.contains(word)).collect()
    }

    fn block(address: &str, lasts: Duration) -> String {
        guard_block(address.parse().unwrap(), lasts)
    }

    #[test]
    fn drops_only_new_connections_to_its_ports_from_a_blocked_address() {
        let rules = rules(&[2222, 22, 22]);
        assert_eq!(
            lines(&rules, "drop"),
            [
                "tcp dport { 22, 2222 } tcp flags & (fin | syn | rst | ack) == syn ip saddr @blocked4 drop",
                "tcp dport { 22, 2222 } tcp flags & (fin | syn | rst | ack) == syn ip6 saddr @blocked6 drop",
            ]
        );
        assert_eq!(
            lines(&rules, "accept"),
            ["type filter hook input priority filter; policy accept;"],
            "it lets in nothing by a rule of its own"
        );
        for verdict in ["reject", "queue", "jump", "goto"] {
            assert!(!rules.contains(verdict), "{verdict}: {rules}");
        }
    }

    #[test]
    fn has_no_text_without_a_port() {
        assert_eq!(guard_rules(&BTreeSet::new()), None);
    }

    #[test]
    fn keeps_sets_whose_entries_end_and_that_cannot_grow_past_a_size() {
        let rules = rules(&[22]);
        assert_eq!(lines(&rules, "set "), ["set blocked4 {", "set blocked6 {"]);
        assert_eq!(lines(&rules, "_addr"), ["type ipv4_addr", "type ipv6_addr"]);
        assert_eq!(lines(&rules, "size"), ["size 16384"; 2]);
        let (sets, _) = rules.split_once("chain").unwrap();
        assert_eq!(lines(sets, "flags"), ["flags timeout", "flags interval, timeout"], "/64s are ranges");
        assert_eq!(lines(&rules, "timeout 10m").len(), 2);
    }

    #[test]
    fn empties_its_chain_alone_before_it_fills_it() {
        let rules = rules(&[22]);
        assert_eq!(lines(&rules, "flush"), ["flush chain inet weft_ssh_guard input"]);
        assert!(!rules.contains("delete") && !rules.contains("destroy"), "the sets stay: {rules}");
        let (before, after) = rules.split_once("flush chain").unwrap();
        assert!(before.contains("chain input {") && !before.contains("drop"), "{before}");
        assert_eq!(lines(after, "drop").len(), 2, "{after}");
        assert_eq!(lines(&rules, "table"), ["table inet weft_ssh_guard {"; 2], "no table but its own");
    }

    #[test]
    fn blocks_one_address_for_the_time_given_also_when_it_is_blocked() {
        assert_eq!(
            block("203.0.113.7", Duration::from_secs(600)),
            "add element inet weft_ssh_guard blocked4 { 203.0.113.7 timeout 600s }\n\
             delete element inet weft_ssh_guard blocked4 { 203.0.113.7 }\n\
             add element inet weft_ssh_guard blocked4 { 203.0.113.7 timeout 600s }\n"
        );
        assert_eq!(
            block("::ffff:203.0.113.7", Duration::from_secs(9)),
            block("203.0.113.7", Duration::from_secs(9))
        );
    }

    #[test]
    fn ends_the_block_of_one_address_or_of_all_and_leaves_the_rules() {
        assert_eq!(
            guard_unblock("203.0.113.7".parse().unwrap()),
            "add element inet weft_ssh_guard blocked4 { 203.0.113.7 timeout 1s }\n\
             delete element inet weft_ssh_guard blocked4 { 203.0.113.7 }\n"
        );
        let text = guard_unblock("2001:db8:1:2:3:4:5:6".parse().unwrap());
        assert_eq!(lines(&text, "blocked6 { 2001:db8:1:2::/64 ").len(), 2, "{text}");
        assert_eq!(
            guard_unblock_all(),
            "flush set inet weft_ssh_guard blocked4\nflush set inet weft_ssh_guard blocked6\n"
        );
    }

    #[test]
    fn blocks_an_ipv6_address_as_its_64() {
        let text = block("2001:db8:1:2:3:4:5:6", Duration::from_secs(600));
        assert_eq!(lines(&text, "blocked6 { 2001:db8:1:2::/64 ").len(), 3, "{text}");
    }

    #[test]
    fn never_blocks_for_no_time_which_would_be_for_ever() {
        for (lasts, said) in
            [(0, "timeout 1s }"), (1, "timeout 1s }"), (1000, "timeout 1s }"), (1001, "timeout 2s }")]
        {
            let text = block("203.0.113.7", Duration::from_millis(lasts));
            assert_eq!(lines(&text, said).len(), 2, "{lasts} ms: {text}");
        }
    }

    #[test]
    fn removes_its_own_table_also_where_there_is_none() {
        assert_eq!(guard_removal(), "table inet weft_ssh_guard\ndelete table inet weft_ssh_guard\n");
    }
}
