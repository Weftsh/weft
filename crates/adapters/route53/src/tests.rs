//! The adapter against the stand-in for Route 53's API (`stand_in`): no test reaches AWS.

use weft_domain::Zone;
use weft_ports::Dns;

use super::*;
use crate::stand_in::{Account, KEY_ID, Stored, account, key, make, run, serve, stored};

/// The contract's domain, `weft.test`, in the stand-in.
async fn contract() -> (weft_testkit::dns::Domain<Route53>, super::stand_in::Shared) {
    let (dns, account) = make().await;
    (weft_testkit::dns::Domain::stand_in(dns), account)
}

weft_testkit::dns_contract!(async contract(), run);

#[test]
fn a_pass_finishes_what_a_change_cut_off_left() {
    run(async {
        let (domain, account) = contract().await;
        let writes_left = |left| account.lock().unwrap().writes_left = left;
        let held = || account.lock().unwrap().sets.iter().filter(|r| r.name == "shop.weft.test.").count();
        weft_testkit::dns::a_pass_finishes_what_a_change_cut_off_left(&domain, writes_left, held).await;
    });
}

/// The contract under a domain of its own inside the zone, as a run against a real zone has it (decision 0125).
mod under_a_domain_deep_in_its_zone {
    use super::*;

    const NESTED: &str = "c1.weft-contract.weft.test";

    async fn contract() -> (weft_testkit::dns::Domain<Route53>, super::super::stand_in::Shared) {
        let account = account(&[("ZWEFT", "weft.test.", false), ("ZOTHER", "other.test.", false)]);
        let dns = Route53::at(&serve(Arc::clone(&account)).await, key(KEY_ID), &[NESTED], &Trust::default());
        (weft_testkit::dns::Domain::new(dns, NESTED), account)
    }

    weft_testkit::dns_contract!(async contract(), run);

    /// What a real zone's guard does when a case ends half-way (decision 0125), proved where it costs nothing.
    #[test]
    fn a_cases_guard_removes_what_it_left_under_its_domain_alone() {
        run(async {
            let (domain, account) = contract().await;
            let beside = Route53::at(
                &serve(Arc::clone(&account)).await,
                key(KEY_ID),
                &["weft.test"],
                &Trust::default(),
            );
            beside.publish("shop.weft.test", &at(&["198.51.100.8"])).await.unwrap();
            domain.dns.publish(&domain.under("shop"), &at(&["198.51.100.7"])).await.unwrap();
            let proved = domain.under("_acme-challenge");
            domain.dns.add_challenge(&proved, &format!("{}A", "a".repeat(42))).await.unwrap();

            drop(weft_testkit::dns::Leftovers::new(&domain, run));

            let kept = names(beside.published().await.unwrap());
            assert_eq!(kept, [("shop.weft.test".to_owned(), at(&["198.51.100.8"]))], "only the case's own");
            assert!(beside.challenges().await.unwrap().is_empty());
        });
    }
}

fn at(addresses: &[&str]) -> BTreeSet<IpAddr> {
    addresses.iter().map(|a| a.parse().unwrap()).collect()
}

fn names(zone: Zone) -> Vec<(String, BTreeSet<IpAddr>)> {
    zone.into_iter().collect()
}

#[test]
fn marks_each_name_it_keeps_and_changes_it_in_one_batch() {
    run(async {
        let (dns, account) = make().await;
        dns.publish("Shop.Weft.Test.", &at(&["198.51.100.7", "2001:db8::7"])).await.unwrap();
        let ours = |a: &Account| -> Vec<Stored> {
            a.sets.iter().filter(|s| s.name == "shop.weft.test.").cloned().collect()
        };
        let mut kept = ours(&account.lock().unwrap());
        kept.sort_by(|a, b| a.kind.cmp(&b.kind));
        let shape: Vec<(&str, &str, Vec<String>)> =
            kept.iter().map(|s| (s.kind.as_str(), s.ttl.as_str(), s.values.clone())).collect();
        assert_eq!(
            shape,
            [
                ("A", "60", vec!["198.51.100.7".to_owned()]),
                ("AAAA", "60", vec!["2001:db8::7".to_owned()]),
                ("TXT", "60", vec![MARK.to_owned()])
            ]
        );
        assert_eq!(account.lock().unwrap().batches, 1, "the records and their mark in one batch");
        dns.publish("shop.weft.test", &at(&["198.51.100.7", "2001:db8::7"])).await.unwrap();
        assert_eq!(account.lock().unwrap().batches, 1, "nothing to change, nothing sent");
        dns.publish("shop.weft.test", &BTreeSet::new()).await.unwrap();
        assert!(ours(&account.lock().unwrap()).is_empty(), "the mark goes with the records");
        assert_eq!(account.lock().unwrap().batches, 2);
    });
}

#[test]
fn leaves_every_record_it_did_not_make() {
    run(async {
        let (dns, account) = make().await;
        account.lock().unwrap().sets.extend([
            stored("ZWEFT", "www.weft.test.", "A", &["192.0.2.1"]),
            stored("ZWEFT", "weft.test.", "MX", &["10 mail.weft.test."]),
            stored("ZWEFT", "mail.weft.test.", "TXT", &["\"v=spf1 -all\""]),
        ]);
        let theirs = account.lock().unwrap().sets.clone();
        dns.publish("shop.weft.test", &at(&["198.51.100.7"])).await.unwrap();
        assert_eq!(
            names(dns.published().await.unwrap()),
            [("shop.weft.test".to_owned(), at(&["198.51.100.7"]))]
        );
        dns.publish("shop.weft.test", &BTreeSet::new()).await.unwrap();
        assert_eq!(
            account.lock().unwrap().sets,
            theirs,
            "the zone's own records and the owner's are as they were"
        );
    });
}

#[test]
fn refuses_a_name_where_the_owner_has_records_of_its_kinds() {
    run(async {
        let (dns, account) = make().await;
        account.lock().unwrap().sets.push(stored(
            "ZWEFT",
            "shop.weft.test.",
            "CNAME",
            &["elsewhere.example."],
        ));
        let Err(DnsError::Refused(why)) = dns.publish("shop.weft.test", &at(&["198.51.100.7"])).await else {
            panic!("the owner's CNAME keeps Weft off the name")
        };
        assert!(why.contains("CNAME"), "{why}");
        dns.publish("shop.weft.test", &BTreeSet::new()).await.unwrap();
        assert_eq!(account.lock().unwrap().sets.iter().filter(|s| s.kind == "CNAME").count(), 1);
        assert!(names(dns.published().await.unwrap()).is_empty());
    });
}

#[test]
fn finds_the_public_zone_that_holds_each_domain_and_reads_a_shared_zone_once() {
    run(async {
        let account =
            account(&[("ZPRIVATE", "apps.example.test.", true), ("ZEXAMPLE", "example.test.", false)]);
        let base = serve(Arc::clone(&account)).await;
        let dns = Route53::at(
            &base,
            key(KEY_ID),
            &["apps.example.test", "preview.apps.example.test"],
            &Trust::default(),
        );
        dns.publish("shop.apps.example.test", &at(&["198.51.100.7"])).await.unwrap();
        dns.publish("main--shop.preview.apps.example.test", &at(&["198.51.100.8"])).await.unwrap();
        let private: Vec<String> = account
            .lock()
            .unwrap()
            .sets
            .iter()
            .filter(|s| s.zone == "ZPRIVATE")
            .map(|s| s.kind.clone())
            .collect();
        assert_eq!(private, ["SOA", "NS"], "nothing of Weft's in the private zone");
        let expected = [
            ("main--shop.preview.apps.example.test".to_owned(), at(&["198.51.100.8"])),
            ("shop.apps.example.test".to_owned(), at(&["198.51.100.7"])),
        ];
        assert_eq!(names(dns.published().await.unwrap()), expected);
    });
}

#[test]
fn reads_every_page_of_a_long_zone() {
    run(async {
        let (dns, account) = make().await;
        account.lock().unwrap().page_size = 2;
        for n in 1..=5 {
            dns.publish(&format!("app{n}.weft.test"), &at(&["198.51.100.7"])).await.unwrap();
        }
        assert_eq!(dns.published().await.unwrap().len(), 5);
    });
}

#[test]
fn gives_up_on_a_zone_that_always_has_another_page() {
    run(async {
        let (dns, account) = make().await;
        account.lock().unwrap().always_another_page = true;
        let Err(DnsError::Unavailable(why)) = dns.published().await else {
            panic!("a list without end is none")
        };
        assert_eq!(why, format!("Route 53 listed more than {MOST_PAGES} pages of ZWEFT's records"));
        assert_eq!(account.lock().unwrap().pages_asked, MOST_PAGES);
    });
}

#[test]
fn says_the_key_was_refused_and_what_it_needs() {
    run(async {
        let (_, account) = make().await;
        let dns =
            Route53::at(&serve(account).await, key("AKIDSOMEONEELSE"), &["weft.test"], &Trust::default());
        let Err(DnsError::Refused(why)) = dns.published().await else { panic!("another key is refused") };
        assert!(
            why.contains("InvalidClientTokenId") && why.contains("route53:ChangeResourceRecordSets"),
            "{why}"
        );
    });
}

#[test]
fn says_when_no_public_zone_holds_a_domain() {
    run(async {
        let account = account(&[("ZPRIVATE", "weft.test.", true)]);
        let dns = Route53::at(&serve(account).await, key(KEY_ID), &["weft.test"], &Trust::default());
        let Err(DnsError::Refused(why)) = dns.published().await else {
            panic!("only a private zone holds it")
        };
        assert!(why.contains("no public hosted zone holding weft.test"), "{why}");
    });
}

#[test]
fn refuses_a_name_outside_its_domains_and_the_domain_itself() {
    run(async {
        let (dns, account) = make().await;
        let before = account.lock().unwrap().sets.clone();
        for name in ["shop.other.test", "weft.test", "notweft.test"] {
            let refused = dns.publish(name, &at(&["198.51.100.7"])).await;
            assert!(matches!(refused, Err(DnsError::Refused(_))), "{name}: {refused:?}");
        }
        assert_eq!(account.lock().unwrap().sets, before);
    });
}

#[test]
fn waits_for_the_next_pass_when_route_53_is_busy_or_changed_meanwhile() {
    run(async {
        let (dns, account) = make().await;
        dns.publish("shop.weft.test", &at(&["198.51.100.7"])).await.unwrap();
        account.lock().unwrap().throttled = true;
        assert!(matches!(dns.published().await, Err(DnsError::Limited { .. })));
        account.lock().unwrap().throttled = false;
        // Another control plane moved the name after this one read it: its deletion no longer matches.
        let stale = RecordSet { ttl: "60".into(), values: vec!["198.51.100.1".into()] };
        let batch = batch("shop.weft.test", &[("DELETE", "A", stale)]);
        let stale_delete = dns.inner.api.post("/2013-04-01/hostedzone/ZWEFT/rrset/", &batch);
        assert!(
            matches!(stale_delete, Err(DnsError::Unavailable(ref why)) if why.contains("do not match")),
            "{stale_delete:?}"
        );
    });
}

#[test]
fn is_unavailable_when_route_53_cannot_be_reached() {
    run(async {
        let held = weft_testkit::closed_port();
        let closed = format!("http://{}", held.address());
        let dns = Route53::at(&closed, key(KEY_ID), &["weft.test"], &Trust::default());
        assert!(matches!(dns.published().await, Err(DnsError::Unavailable(_))));
    });
}

const PROVED: &str = "_acme-challenge.weft.test";

fn digest(c: char) -> String {
    std::iter::repeat_n(c, 42).chain(std::iter::once('A')).collect()
}

/// The TXT set at the challenge name, as Route 53 holds it.
fn challenge_set(account: &Account) -> Option<Stored> {
    account.sets.iter().find(|s| s.name == format!("{PROVED}.") && s.kind == "TXT").cloned()
}

#[test]
fn keeps_a_challenge_values_in_one_marked_set() {
    run(async {
        let (dns, account) = make().await;
        let (a, b) = (digest('a'), digest('b'));
        dns.add_challenge(PROVED, &b).await.unwrap();
        dns.add_challenge(PROVED, &a).await.unwrap();
        let set = challenge_set(&account.lock().unwrap()).unwrap();
        assert_eq!(set.ttl, "60");
        assert_eq!(set.values, [CHALLENGE_MARK.to_owned(), format!("\"{a}\""), format!("\"{b}\"")]);
        dns.remove_challenge(PROVED, &a).await.unwrap();
        dns.remove_challenge(PROVED, &b).await.unwrap();
        assert_eq!(challenge_set(&account.lock().unwrap()), None, "a set with no value left is removed");
        assert_eq!(account.lock().unwrap().batches, 4, "one batch a change");
    });
}

#[test]
fn makes_its_change_again_on_a_set_another_control_plane_changed_meanwhile() {
    run(async {
        let (dns, account) = make().await;
        let (a, b, c) = (digest('a'), digest('b'), digest('c'));
        dns.add_challenge(PROVED, &a).await.unwrap();
        let theirs = [CHALLENGE_MARK, &format!("\"{a}\""), &format!("\"{b}\"")];
        let mut landed = stored("ZWEFT", &format!("{PROVED}."), "TXT", &theirs);
        landed.ttl = "60".into();
        account.lock().unwrap().elsewhere = Some(landed);
        dns.add_challenge(PROVED, &c).await.unwrap();
        let listed: Vec<_> = dns.challenges().await.unwrap().into_iter().collect();
        assert_eq!(listed, [(PROVED.to_owned(), BTreeSet::from([a, b, c]))], "the other plane's value stays");
    });
}

#[test]
fn leaves_a_challenge_name_its_owner_keeps() {
    run(async {
        let (dns, account) = make().await;
        let theirs = stored("ZWEFT", &format!("{PROVED}."), "TXT", &["\"the owner's own validation\""]);
        account.lock().unwrap().sets.push(theirs.clone());
        let refused = dns.add_challenge(PROVED, &digest('a')).await;
        assert!(
            matches!(refused, Err(DnsError::Refused(ref why)) if why.contains("its owner's")),
            "{refused:?}"
        );
        dns.remove_challenge(PROVED, &digest('a')).await.unwrap();
        assert_eq!(challenge_set(&account.lock().unwrap()), Some(theirs));
        assert!(dns.challenges().await.unwrap().is_empty());
        let outside = dns.add_challenge("_acme-challenge.other.test", &digest('a')).await;
        assert!(matches!(outside, Err(DnsError::Refused(_))), "{outside:?}");
    });
}

#[test]
fn never_follows_a_redirect_off_its_api_and_so_never_hands_a_session_token_there() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        let credentials = Credentials { session_token: Some("the-session-token".into()), ..key(KEY_ID) };
        let dns = Route53::at(&vendor.url, credentials, &["weft.test"], &Trust::default());
        assert!(dns.publish("shop.weft.test", &at(&["203.0.113.7"])).await.is_err());
        vendor.assert_nothing_followed();
    });
}

/// A control plane lists it again and again, so each call of a listing costs the provider's allowance thousands an hour.
#[test]
fn a_pass_lists_its_zone_once_for_the_names_and_the_challenges_both() {
    run(async {
        let (dns, account) = make().await;
        for n in 1..=4 {
            dns.publish(&format!("app{n}.weft.test"), &at(&["198.51.100.7"])).await.unwrap();
        }
        dns.add_challenge("_acme-challenge.weft.test", &digest('a')).await.unwrap();
        {
            let mut account = account.lock().unwrap();
            (account.page_size, account.pages_asked) = (2, 0);
        }
        let listing = dns.listed().await.unwrap();
        assert_eq!((listing.names.len(), listing.challenges.len()), (4, 1));
        // Four names of an address set and a mark set each, a value's set, and the zone's own SOA and NS: eleven, two a page.
        assert_eq!((account.lock().unwrap().pages_asked, listing.calls), (6, 6));
    });
}

#[test]
fn reads_no_more_of_an_answer_without_end_than_its_most() {
    run(async {
        let vendor = weft_testkit::endless::Endless::start();
        let dns = Route53::at(&vendor.url, key(KEY_ID), &["weft.test"], &Trust::default());
        assert!(dns.publish("shop.weft.test", &at(&["203.0.113.7"])).await.is_err());
        vendor.assert_cut_off_at(weft_ports::MOST_ANSWER);
    });
}
