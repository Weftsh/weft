//! DNS and the address list may delay an order, never forbid it, whatever either says; no host is asked for faster
//! than its refusals allow; and a name that plainly leads elsewhere never costs an order at once.

use proptest::prelude::*;

use super::*;

const NOW: Timestamp = Timestamp::from_millis(1_797_811_200_000);

fn ips(addresses: &[&str]) -> BTreeSet<IpAddr> {
    addresses.iter().map(|address| address.parse().unwrap()).collect()
}

/// Where a name DNS gives `resolved` leads, for a server that knows itself as `own` and is passed the host's challenges
/// by `passing`.
fn led(resolved: &[&str], own: &[&str], passing: &[&str]) -> Leads {
    let resolved: Vec<IpAddr> = resolved.iter().map(|address| address.parse().unwrap()).collect();
    let (own, passing, forwarding) = (&ips(own), &ips(passing), &ips(&[LEFT]));
    leads(&resolved, Reached { own, passing, forwarding, behind_cloudflare: false })
}

const OURS: &str = "95.217.0.50";
const OURS_V6: &str = "2a01:4f9::50";
const HOME: &str = "95.217.0.51";
/// A server some other app moved here from.
const LEFT: &str = "95.217.0.52";
const THEIRS: &str = "93.184.216.34";
const THEIRS_V6: &str = "2606:2800:220:1::1";

#[test]
fn leads_here_at_this_servers_address_or_one_that_passes_challenges_on() {
    assert_eq!(led(&[OURS], &[OURS], &[]), Leads::Here);
    assert_eq!(led(&[THEIRS, OURS], &[OURS], &[]), Leads::Here, "one of several A records is enough");
    assert_eq!(led(&[HOME], &[OURS], &[HOME]), Leads::Here);
    assert_eq!(led(&[THEIRS, OURS_V6], &[OURS_V6], &[]), Leads::Here, "asked at its AAAA record first");
}

#[test]
fn leads_elsewhere_only_where_every_server_said_its_address_in_that_family() {
    assert_eq!(led(&[], &[OURS], &[]), Leads::Elsewhere, "no record yet");
    assert_eq!(led(&[], &[], &[]), Leads::Elsewhere);
    assert_eq!(led(&[THEIRS], &[OURS], &[HOME]), Leads::Elsewhere);
    assert_eq!(
        led(&[THEIRS, THEIRS_V6], &[OURS], &[]),
        Leads::Elsewhere,
        "its A record would be this server's"
    );
    assert_eq!(led(&[THEIRS], &[OURS_V6], &[]), Leads::Unsure, "this server never said its IPv4 address");
    assert_eq!(led(&[THEIRS], &[OURS], &[OURS_V6]), Leads::Unsure, "nor did one that passes challenges on");
    assert_eq!(led(&[THEIRS], &[OURS], &["10.0.0.7"]), Leads::Unsure, "that one is behind NAT");
}

#[test]
fn cannot_tell_from_an_aaaa_record_it_does_not_know_cloudflare_or_its_own_hosts_file() {
    assert_eq!(led(&[OURS, THEIRS_V6], &[OURS], &[]), Leads::Unsure);
    assert_eq!(led(&["104.16.0.5", "2606:4700::5"], &[OURS], &[]), Leads::Unsure);
    assert_eq!(led(&["127.0.1.1"], &[OURS], &[]), Leads::Unsure);
    assert_eq!(led(&[LEFT], &[OURS], &[]), Leads::Unsure, "it may forward this host too");
    let resolved = ["104.16.0.5".parse().unwrap()];
    let (own, none) = (&ips(&[OURS]), &BTreeSet::new());
    let reached = Reached { own, passing: none, forwarding: none, behind_cloudflare: true };
    assert_eq!(leads(&resolved, reached), Leads::Here, "its owner said so");
}

#[test]
fn a_server_that_knows_no_public_address_of_its_own_cannot_tell_where_a_name_leads() {
    // What a control plane before this one sent for a server behind NAT, and what this one sends.
    for own in [&["10.0.0.5"][..], &["127.0.0.1"], &[]] {
        assert_eq!(led(&[THEIRS], own, &[]), Leads::Unsure, "{own:?}");
        assert_eq!(led(&[THEIRS], own, &[HOME]), Leads::Unsure, "{own:?}");
        assert_eq!(led(&[HOME], own, &[HOME]), Leads::Here, "{own:?}: that server is known");
    }
}

fn address() -> impl Strategy<Value = IpAddr> {
    prop_oneof![
        prop::sample::select(vec![
            OURS,
            OURS_V6,
            HOME,
            THEIRS,
            THEIRS_V6,
            "104.16.0.5",
            "10.0.0.5",
            "127.0.1.1",
            "fe80::1"
        ])
        .prop_map(|address| address.parse().unwrap()),
        any::<[u8; 4]>().prop_map(IpAddr::from),
        any::<[u16; 8]>().prop_map(IpAddr::from),
    ]
}

fn addresses() -> impl Strategy<Value = Vec<IpAddr>> {
    prop::collection::vec(address(), 0..4)
}

/// What DNS and the routing table say from one moment on: resolved, own, passing, behind Cloudflare, and for how many
/// of the router's passes.
type Said = (Vec<IpAddr>, Vec<IpAddr>, Vec<IpAddr>, bool, u64);

fn said() -> impl Strategy<Value = Said> {
    (addresses(), addresses(), addresses(), any::<bool>(), 1_u64..800)
}

/// How often the router looks.
const PASS: Duration = Duration::from_secs(10);

/// The orders a router makes of an authority that refuses every one, with where the name led at each: `said` is what
/// DNS and its table say in turn.
fn orders(said: &[Said], certificate: Option<Timestamp>) -> Vec<(Timestamp, Leads, u32)> {
    let (mut now, mut refused, mut parked) = (NOW, None, None);
    let mut made = Vec::new();
    for (resolved, own, passing, behind_cloudflare, passes) in said {
        let own: BTreeSet<IpAddr> = own.iter().copied().collect();
        let passing: BTreeSet<IpAddr> = passing.iter().copied().collect();
        let reached = Reached {
            own: &own,
            passing: &passing,
            forwarding: &passing,
            behind_cloudflare: *behind_cloudflare,
        };
        let led = leads(resolved, reached);
        for _ in 0..*passes {
            if due(certificate, refused, parked, led, now) <= now {
                let refusal = Refused::after(refused, led, now);
                made.push((now, led, refusal.failures));
                (refused, parked) = (Some(refusal), None);
            } else if led == Leads::Elsewhere {
                parked = parked.or(Some(now));
            }
            now = now.plus(PASS);
        }
    }
    made
}

proptest! {
    #[test]
    fn whatever_dns_and_the_address_list_say_a_host_reaches_the_authority_within_the_hour(
        said in prop::collection::vec(said(), 1..6),
        left in prop::option::of(0_u64..3_000_000),
    ) {
        let certificate = left.map(|left| NOW.plus(Duration::from_millis(left)));
        let end = NOW.plus(PASS * u32::try_from(said.iter().map(|said| said.4).sum::<u64>()).unwrap());
        let made = orders(&said, certificate);
        let ends = std::iter::once(NOW).chain(made.iter().map(|order| order.0)).zip(
            made.iter().map(|order| order.0).chain([end]),
        );
        for (from, to) in ends {
            prop_assert!(to.since(from) <= HELD_AT_MOST + PASS, "nothing asked for {:?}", to.since(from));
        }
    }

    #[test]
    fn no_host_is_asked_for_again_before_its_refusals_allow(said in prop::collection::vec(said(), 1..6)) {
        for pair in orders(&said, None).windows(2) {
            let [(before, _, failures), (after, led, _)] = pair else { continue };
            let least = match led {
                Leads::Here => retry_after(*failures),
                Leads::Unsure => UNSURE_RETRY,
                Leads::Elsewhere => HELD_AT_MOST,
            };
            prop_assert!(after.since(*before) >= least, "{led:?} after {failures}: {:?}", after.since(*before));
        }
    }

    #[test]
    fn a_name_that_does_not_lead_here_never_spends_what_the_authority_forgives(
        said in prop::collection::vec(said(), 1..6),
    ) {
        let made = orders(&said, None);
        for (n, (at, _, _)) in made.iter().enumerate() {
            let hour: Vec<_> = made[n..].iter().take_while(|order| order.0.since(*at) < HELD_AT_MOST).collect();
            if hour.iter().all(|order| order.1 != Leads::Here) {
                prop_assert!(hour.len() <= 4, "{} doomed orders in an hour", hour.len());
            }
        }
        let first = said.first().map(|(resolved, own, passing, behind_cloudflare, _)| {
            let (own, passing) = (own.iter().copied().collect(), passing.iter().copied().collect());
            leads(resolved, Reached { own: &own, passing: &passing, forwarding: &passing, behind_cloudflare: *behind_cloudflare })
        });
        if first == Some(Leads::Elsewhere) {
            prop_assert!(made.first().is_none_or(|order| order.0 > NOW), "asked at once for a name led elsewhere");
        }
    }

    #[test]
    fn a_certificate_in_force_is_renewed_as_its_refusals_allow_whatever_dns_says(
        resolved in addresses(), own in addresses(), failures in 0_u32..9, parked in any::<bool>(),
    ) {
        let (own, none): (BTreeSet<IpAddr>, _) = (own.into_iter().collect(), BTreeSet::new());
        let led = leads(&resolved, Reached { own: &own, passing: &none, forwarding: &none, behind_cloudflare: false });
        let refused = (failures > 0).then_some(Refused { at: NOW, failures });
        let until = NOW.plus(Duration::from_secs(20 * 24 * 3600));
        let next = due(Some(until), refused, parked.then_some(NOW), led, NOW);
        let ladder = refused.map_or(Duration::ZERO, |refused| retry_after(refused.failures));
        prop_assert_eq!(next.since(NOW), ladder);
    }
}
