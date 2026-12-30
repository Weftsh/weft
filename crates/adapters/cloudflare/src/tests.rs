//! The adapter against the stand-in for Cloudflare's API (`stand_in.rs`).

use weft_ports::Dns;

use super::stand_in::{TOKEN, account, make, run, serve, someone_elses};
use super::*;

/// The contract's domain, `weft.test`, in the stand-in.
async fn contract() -> (weft_testkit::dns::Domain<Cloudflare>, super::stand_in::Shared) {
    let (dns, account) = make().await;
    (weft_testkit::dns::Domain::stand_in(dns), account)
}

weft_testkit::dns_contract!(async contract(), run);

#[test]
fn a_pass_finishes_what_a_change_cut_off_left() {
    run(async {
        let (domain, account) = contract().await;
        let writes_left = |left| account.lock().unwrap().writes_left = left;
        let held = || account.lock().unwrap().records.iter().filter(|r| r.name == "shop.weft.test").count();
        weft_testkit::dns::a_pass_finishes_what_a_change_cut_off_left(&domain, writes_left, held).await;
    });
}

/// The contract under a domain of its own inside the zone, as a run against a real zone has it (decision 0125).
mod under_a_domain_deep_in_its_zone {
    use super::*;

    const NESTED: &str = "c1.weft-contract.weft.test";

    async fn contract() -> (weft_testkit::dns::Domain<Cloudflare>, super::super::stand_in::Shared) {
        let account = account(&[("z-weft", "weft.test"), ("z-other", "other.test")]);
        let dns = Cloudflare::at(&serve(Arc::clone(&account)).await, TOKEN, &[NESTED], &Trust::default());
        (weft_testkit::dns::Domain::new(dns, NESTED), account)
    }

    weft_testkit::dns_contract!(async contract(), run);

    /// What a real zone's guard does when a case ends half-way (decision 0125), proved where it costs nothing.
    #[test]
    fn a_cases_guard_removes_what_it_left_under_its_domain_alone() {
        run(async {
            let (domain, account) = contract().await;
            let beside =
                Cloudflare::at(&serve(Arc::clone(&account)).await, TOKEN, &["weft.test"], &Trust::default());
            beside.publish("shop.weft.test", &at(&["198.51.100.8"])).await.unwrap();
            domain.dns.publish(&domain.under("shop"), &at(&["198.51.100.7"])).await.unwrap();
            let proved = domain.under("_acme-challenge");
            domain.dns.add_challenge(&proved, &format!("{}A", "a".repeat(42))).await.unwrap();

            drop(weft_testkit::dns::Leftovers::new(&domain, run));

            let kept: Vec<_> = beside.published().await.unwrap().into_iter().collect();
            assert_eq!(kept, [("shop.weft.test".to_owned(), at(&["198.51.100.8"]))], "only the case's own");
            assert!(beside.challenges().await.unwrap().is_empty());
        });
    }
}

fn at(addresses: &[&str]) -> BTreeSet<IpAddr> {
    addresses.iter().map(|a| a.parse().unwrap()).collect()
}

#[test]
fn leaves_every_record_it_did_not_make() {
    run(async {
        let (dns, account) = make().await;
        let theirs = vec![
            someone_elses("www", "A", "www.weft.test", "192.0.2.1", ""),
            someone_elses("mine", "A", "shop.weft.test", "192.0.2.2", "the owner's own"),
            someone_elses("spf", "TXT", "shop.weft.test", "v=spf1 -all", MARK),
        ];
        account.lock().unwrap().records.clone_from(&theirs);
        dns.publish("shop.weft.test", &at(&["198.51.100.7"])).await.unwrap();
        let ours = [("shop.weft.test".to_owned(), at(&["198.51.100.7"]))];
        assert_eq!(dns.published().await.unwrap().into_iter().collect::<Vec<_>>(), ours);
        dns.publish("shop.weft.test", &BTreeSet::new()).await.unwrap();
        assert_eq!(account.lock().unwrap().records, theirs, "nothing of the owner's is changed or removed");
    });
}

#[test]
fn makes_dns_only_records_that_resolvers_keep_for_a_minute() {
    run(async {
        let (dns, account) = make().await;
        dns.publish("Shop.Weft.Test.", &at(&["198.51.100.7", "2001:db8::7"])).await.unwrap();
        let records = account.lock().unwrap().records.clone();
        let made: Vec<(&str, &str, &str, u64, bool, &str)> = records
            .iter()
            .map(|r| {
                (r.kind.as_str(), r.name.as_str(), r.content.as_str(), r.ttl, r.proxied, r.comment.as_str())
            })
            .collect();
        assert_eq!(
            made,
            [
                ("A", "shop.weft.test", "198.51.100.7", 60, false, MARK),
                ("AAAA", "shop.weft.test", "2001:db8::7", 60, false, MARK)
            ]
        );
    });
}

#[test]
fn finds_the_zone_that_holds_each_domain_and_reads_a_shared_zone_once() {
    run(async {
        let account = account(&[("z-example", "example.test")]);
        let base = serve(Arc::clone(&account)).await;
        let dns = Cloudflare::at(
            &base,
            TOKEN,
            &["apps.example.test", "preview.apps.example.test"],
            &Trust::default(),
        );
        dns.publish("shop.apps.example.test", &at(&["198.51.100.7"])).await.unwrap();
        dns.publish("main--shop.preview.apps.example.test", &at(&["198.51.100.8"])).await.unwrap();
        let mut left_behind = someone_elses("old", "A", "old.example.test", "192.0.2.9", MARK);
        left_behind.zone = "z-example".into();
        account.lock().unwrap().records.push(left_behind);
        let published: Vec<_> = dns.published().await.unwrap().into_iter().collect();
        let expected = [
            ("main--shop.preview.apps.example.test".to_owned(), at(&["198.51.100.8"])),
            ("shop.apps.example.test".to_owned(), at(&["198.51.100.7"])),
        ];
        assert_eq!(published, expected, "only names under Weft's domains, each once");
    });
}

#[test]
fn reads_every_page_of_a_long_list() {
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
fn gives_up_on_a_list_that_always_has_another_page() {
    run(async {
        let (dns, account) = make().await;
        account.lock().unwrap().always_another_page = true;
        let Err(DnsError::Unavailable(why)) = dns.published().await else {
            panic!("a list without end is none")
        };
        assert_eq!(why, format!("Cloudflare listed more than {MOST_PAGES} pages of z-weft's records"));
        assert_eq!(account.lock().unwrap().pages_asked, MOST_PAGES);
    });
}

#[test]
fn takes_a_change_another_control_plane_made_a_moment_before() {
    run(async {
        let (dns, account) = make().await;
        let mut made_elsewhere = someone_elses("elsewhere1", "A", "shop.weft.test", "198.51.100.7", MARK);
        made_elsewhere.ttl = 60;
        account.lock().unwrap().records.push(made_elsewhere);
        account.lock().unwrap().lists_lag = true;
        dns.publish("shop.weft.test", &at(&["198.51.100.7"])).await.unwrap();
        account.lock().unwrap().lists_lag = false;
        account.lock().unwrap().removed_elsewhere = true;
        dns.publish("shop.weft.test", &BTreeSet::new()).await.unwrap();
    });
}

#[test]
fn says_the_token_was_refused_and_what_it_needs() {
    run(async {
        let (_, account) = make().await;
        let dns = Cloudflare::at(&serve(account).await, "not-the-token", &["weft.test"], &Trust::default());
        let Err(DnsError::Refused(why)) = dns.published().await else { panic!("a wrong token is refused") };
        assert!(why.contains("Authentication error (10000)") && why.contains("Zone → DNS → Edit"), "{why}");
    });
}

#[test]
fn says_when_no_zone_it_can_see_holds_a_domain() {
    run(async {
        let (_, account) = make().await;
        let dns = Cloudflare::at(&serve(account).await, TOKEN, &["weft.example"], &Trust::default());
        let Err(DnsError::Refused(why)) = dns.published().await else { panic!("no zone holds weft.example") };
        assert!(why.contains("no zone holding weft.example"), "{why}");
    });
}

#[test]
fn refuses_a_name_outside_its_domains_and_the_domain_itself() {
    run(async {
        let (dns, account) = make().await;
        for name in ["shop.other.test", "weft.test", "notweft.test"] {
            let refused = dns.publish(name, &at(&["198.51.100.7"])).await;
            assert!(matches!(refused, Err(DnsError::Refused(_))), "{name}: {refused:?}");
        }
        assert!(account.lock().unwrap().records.is_empty());
    });
}

#[test]
fn is_unavailable_when_cloudflare_cannot_be_reached() {
    run(async {
        let held = weft_testkit::closed_port();
        let closed = format!("http://{}/client/v4", held.address());
        let dns = Cloudflare::at(&closed, TOKEN, &["weft.test"], &Trust::default());
        assert!(matches!(dns.published().await, Err(DnsError::Unavailable(_))));
    });
}

fn digest(c: char) -> String {
    std::iter::repeat_n(c, 42).chain(std::iter::once('A')).collect()
}

#[test]
fn keeps_each_challenge_value_in_a_txt_record_of_its_own_beside_the_owners() {
    run(async {
        let (dns, account) = make().await;
        let theirs = vec![
            someone_elses("old", "TXT", "_acme-challenge.weft.test", "\"left by another client\"", ""),
            someone_elses("note", "TXT", "_acme-challenge.weft.test", &format!("\"{}\"", digest('n')), MARK),
        ];
        account.lock().unwrap().records.clone_from(&theirs);
        let (a, b) = (digest('a'), digest('b'));
        dns.add_challenge("_acme-challenge.weft.test", &a).await.unwrap();
        dns.add_challenge("_acme-challenge.weft.test", &b).await.unwrap();
        let made: Vec<(String, String, String, u64, String)> = account.lock().unwrap().records[2..]
            .iter()
            .map(|r| (r.kind.clone(), r.name.clone(), r.content.clone(), r.ttl, r.comment.clone()))
            .collect();
        let record = |value: &str| {
            let at = "_acme-challenge.weft.test".to_owned();
            ("TXT".to_owned(), at, format!("\"{value}\""), 60, CHALLENGE_MARK.to_owned())
        };
        assert_eq!(made, [record(&a), record(&b)]);
        let listed: Vec<_> = dns.challenges().await.unwrap().into_iter().collect();
        assert_eq!(
            listed,
            [("_acme-challenge.weft.test".to_owned(), BTreeSet::from([a.clone(), b.clone()]))]
        );
        dns.remove_challenge("_acme-challenge.weft.test", &a).await.unwrap();
        dns.remove_challenge("_acme-challenge.weft.test", &b).await.unwrap();
        assert_eq!(account.lock().unwrap().records, theirs, "nothing of the owner's is changed or removed");
    });
}

#[test]
fn refuses_a_challenge_outside_its_domains() {
    run(async {
        let (dns, account) = make().await;
        let refused = dns.add_challenge("_acme-challenge.other.test", &digest('a')).await;
        assert!(matches!(refused, Err(DnsError::Refused(_))), "{refused:?}");
        assert!(account.lock().unwrap().records.is_empty());
    });
}

#[test]
fn never_follows_a_redirect_off_its_api() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        let dns = Cloudflare::at(&vendor.url, TOKEN, &["weft.test"], &Trust::default());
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
        // Four names of an address each, and a value: five records, two a page.
        assert_eq!((account.lock().unwrap().pages_asked, listing.calls), (3, 3));
    });
}

#[test]
fn says_how_long_to_wait_when_it_has_made_all_the_calls_it_may() {
    run(async {
        let (dns, account) = make().await;
        account.lock().unwrap().limited = Some("300");
        let refused = dns.listed().await;
        assert!(
            matches!(refused, Err(DnsError::Limited { wait: Some(wait), .. }) if wait == Duration::from_secs(300)),
            "{refused:?}"
        );
    });
}

#[test]
fn reads_no_more_of_an_answer_without_end_than_its_most() {
    run(async {
        let vendor = weft_testkit::endless::Endless::start();
        let dns = Cloudflare::at(&vendor.url, TOKEN, &["weft.test"], &Trust::default());
        assert!(dns.publish("shop.weft.test", &at(&["203.0.113.7"])).await.is_err());
        vendor.assert_cut_off_at(weft_ports::MOST_ANSWER);
    });
}
