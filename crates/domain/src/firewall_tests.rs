use std::time::Duration;

use proptest::prelude::*;

use super::*;

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn net(text: &str) -> IpNet {
    IpNet::parse(text).unwrap()
}

fn with(rules: &[(&str, IpAction)]) -> Firewall {
    let mut firewall = Firewall::default();
    for (text, action) in rules {
        firewall.set(net(text), *action).unwrap();
    }
    firewall
}

#[test]
fn lets_everyone_in_with_no_rules() {
    assert!(Firewall::default().admits(ip("203.0.113.7")));
    assert!(Firewall::default().is_open());
}

#[test]
fn refuses_a_blocked_address_and_lets_in_the_rest() {
    let firewall = with(&[("198.51.100.0/24", IpAction::Block)]);
    assert!(!firewall.admits(ip("198.51.100.9")));
    assert!(!firewall.admits(ip("::ffff:198.51.100.9")), "the same address on a dual-stack socket");
    assert!(firewall.admits(ip("203.0.113.7")));
}

#[test]
fn once_any_address_is_allowed_refuses_every_other() {
    let firewall = with(&[("10.0.0.0/8", IpAction::Allow)]);
    assert!(firewall.admits(ip("10.1.2.3")));
    assert!(!firewall.admits(ip("203.0.113.7")));
    assert!(!firewall.admits(ip("2001:db8::1")));
}

#[test]
fn a_block_wins_over_an_allow() {
    let firewall = with(&[("10.0.0.0/8", IpAction::Allow), ("10.6.6.6", IpAction::Block)]);
    assert!(firewall.admits(ip("10.1.2.3")));
    assert!(!firewall.admits(ip("10.6.6.6")));
}

#[test]
fn a_rule_for_the_same_range_changes_its_action_rather_than_adding_one() {
    let mut firewall = with(&[("203.0.113.7", IpAction::Block)]);
    assert_eq!(firewall.set(net("203.0.113.7"), IpAction::Block), Ok(false), "nothing changed");
    assert_eq!(firewall.set(net("203.0.113.7"), IpAction::Allow), Ok(true));
    assert_eq!(firewall.rules.len(), 1);
    assert!(firewall.remove(net("203.0.113.7")));
    assert!(!firewall.remove(net("203.0.113.7")), "already gone");
}

#[test]
fn applies_each_change_and_says_whether_it_changed_anything() {
    let mut firewall = Firewall::default();
    let rule = IpRule { net: net("203.0.113.7"), action: IpAction::Block };
    assert_eq!(firewall.apply(FirewallChange::Set(rule)), Ok(true));
    assert_eq!(firewall.apply(FirewallChange::Set(rule)), Ok(false));
    let limit = RateLimit::new(100, 60).ok();
    assert_eq!(firewall.apply(FirewallChange::Limit(limit)), Ok(true));
    assert_eq!(firewall.apply(FirewallChange::Limit(limit)), Ok(false));
    assert_eq!(firewall.apply(FirewallChange::Remove(rule.net)), Ok(true));
    assert_eq!(firewall.apply(FirewallChange::Limit(None)), Ok(true));
    assert!(firewall.is_open());
    assert_eq!(firewall.apply(FirewallChange::Remove(rule.net)), Ok(false), "nothing to take away");
}

#[test]
fn cloudflare_in_front_is_a_change_of_its_own_that_a_router_cannot_skip() {
    let mut firewall = Firewall::default();
    assert_eq!(firewall.apply(FirewallChange::Cloudflare(true)), Ok(true));
    assert_eq!(firewall.apply(FirewallChange::Cloudflare(true)), Ok(false));
    assert!(!firewall.is_open(), "it changes who reaches the project's custom domains");
    assert!(firewall.admits(ip("198.51.100.4")), "and refuses no address of itself");
    assert_eq!(firewall.apply(FirewallChange::Cloudflare(false)), Ok(true));
    assert!(firewall.is_open());
}

#[test]
fn holds_a_project_to_its_most_rules() {
    let mut firewall = Firewall::default();
    for n in 0..MAX_IP_RULES {
        let n = u32::try_from(n).unwrap();
        firewall.set(IpNet::host(IpAddr::V4(n.into())), IpAction::Block).unwrap();
    }
    assert_eq!(firewall.set(net("203.0.113.7"), IpAction::Block), Err(FirewallError::TooManyRules));
    assert_eq!(firewall.set(net("0.0.0.1"), IpAction::Allow), Ok(true), "changing one is still fine");
}

#[test]
fn a_limit_lets_its_requests_through_at_once_then_one_each_share_of_its_window() {
    let limit = RateLimit::new(3, 60).unwrap();
    let now = Timestamp::from_millis(1_000_000);
    let mut due = None;
    for _ in 0..3 {
        due = Some(limit.take(due, now).unwrap());
    }
    assert_eq!(
        limit.take(due, now),
        Err(Duration::from_secs(20)),
        "the fourth waits for a share of the minute"
    );
    let later = now.plus(Duration::from_secs(20));
    let next = limit.take(due, later).unwrap();
    assert_eq!(limit.take(Some(next), later), Err(Duration::from_secs(20)), "then one each 20 seconds");
    // Quiet for a whole window, an address has all its requests again.
    let quiet = later.plus(Duration::from_secs(60));
    let mut due = Some(next);
    for _ in 0..3 {
        due = Some(limit.take(due, quiet).unwrap());
    }
    assert!(limit.take(due, quiet).is_err());
}

#[test]
fn refuses_a_limit_outside_its_bounds() {
    assert_eq!(RateLimit::new(0, 60), Err(FirewallError::Limit));
    assert_eq!(RateLimit::new(10, 0), Err(FirewallError::Limit));
    assert_eq!(RateLimit::new(MAX_LIMIT_REQUESTS + 1, 60), Err(FirewallError::Limit));
    assert_eq!(RateLimit::new(10, MAX_LIMIT_SECONDS + 1), Err(FirewallError::Limit));
    let limit = RateLimit::new(MAX_LIMIT_REQUESTS, 1).unwrap();
    assert_eq!((limit.requests(), limit.per_seconds()), (MAX_LIMIT_REQUESTS, 1));
}

#[test]
fn never_reads_a_forwarded_address_from_a_peer_it_does_not_trust() {
    let forged = ["10.0.0.1"];
    assert_eq!(client_address(ip("203.0.113.7"), &forged, &[]), ip("203.0.113.7"));
    let proxies = [net("173.245.48.0/20")];
    assert_eq!(client_address(ip("203.0.113.7"), &forged, &proxies), ip("203.0.113.7"));
}

#[test]
fn reads_the_visitor_from_a_trusted_proxy_as_the_rightmost_untrusted_hop() {
    let proxies = [net("173.245.48.0/20"), net("10.0.0.0/8")];
    // The visitor wrote a first hop of their own; the proxies appended what they saw.
    let header = ["6.6.6.6, 198.51.100.4, 173.245.48.9"];
    assert_eq!(client_address(ip("10.0.0.2"), &header, &proxies), ip("198.51.100.4"));
    let split = ["6.6.6.6", "198.51.100.4", "173.245.48.9"];
    assert_eq!(client_address(ip("10.0.0.2"), &split, &proxies), ip("198.51.100.4"), "over several headers");
    assert_eq!(client_address(ip("10.0.0.2"), &[], &proxies), ip("10.0.0.2"), "a proxy that said nothing");
    assert_eq!(
        client_address(ip("10.0.0.2"), &["junk"], &proxies),
        ip("10.0.0.2"),
        "a hop that is not an address"
    );
    assert_eq!(client_address(ip("::ffff:10.0.0.2"), &["198.51.100.4"], &proxies), ip("198.51.100.4"));
}

#[test]
fn a_closed_firewall_refuses_everyone_an_allow_lets_in_too() {
    let mut firewall = Firewall::default();
    firewall.set(IpNet::parse("203.0.113.0/24").unwrap(), IpAction::Allow).unwrap();
    assert!(firewall.admits(ip("203.0.113.7")));
    firewall.close();
    firewall.close();
    for visitor in ["203.0.113.7", "198.51.100.4", "::ffff:203.0.113.7", "2001:db8::1"] {
        assert!(!firewall.admits(ip(visitor)), "{visitor}");
    }
    let rules: Vec<String> = firewall.rules.iter().map(|rule| rule.net.to_string()).collect();
    assert_eq!(rules, ["203.0.113.0/24", "0.0.0.0/0", "::/0"]);
}

proptest! {
    #[test]
    fn a_limit_never_lets_more_than_its_requests_through_at_once_or_twice_them_in_a_window(
        requests in 1u32..20,
        per in 1u64..120,
        gaps in proptest::collection::vec(0u64..5_000, 1..200),
    ) {
        let limit = RateLimit::new(requests, per).unwrap();
        let mut now = Timestamp::from_millis(0);
        let mut due = None;
        let mut passed: Vec<u64> = Vec::new();
        for gap in gaps {
            now = now.plus(Duration::from_millis(gap));
            if let Ok(next) = limit.take(due, now) {
                due = Some(next);
                passed.push(now.as_millis());
            }
        }
        let n = requests as usize;
        for (i, start) in passed.iter().enumerate() {
            let at_once = passed[i..].iter().take_while(|at| **at == *start).count();
            prop_assert!(at_once <= n, "{at_once} at once, limit {requests}");
            // A burst at the start of a window, then one each share of it: never 2 × requests.
            let within = passed[i..].iter().take_while(|at| **at < start + per * 1_000).count();
            prop_assert!(within < 2 * n, "{within} in a window of {per} s, limit {requests}");
        }
    }
}
