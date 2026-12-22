use proptest::prelude::*;

use super::*;

const OURS: OurDomains<'static> = OurDomains { platform: "weft.app", previews: "weft.page" };

fn at(addresses: &[&str]) -> BTreeSet<IpAddr> {
    addresses.iter().map(|a| a.parse().unwrap()).collect()
}

fn zone(entries: &[(&str, &[&str])]) -> Zone {
    entries.iter().map(|(name, addresses)| ((*name).to_owned(), at(addresses))).collect()
}

#[test]
fn holds_only_names_one_label_under_its_own_domains() {
    for ours in ["shop.weft.app", "Shop.Weft.App.", "main--shop.weft.page"] {
        assert!(OURS.holds(ours), "{ours}");
    }
    for theirs in
        ["weft.app", "a.shop.weft.app", "shop.example.com", "evilweft.app", ".weft.app", "weft.page."]
    {
        assert!(!OURS.holds(theirs), "{theirs}");
    }
}

#[test]
fn points_each_name_at_the_public_addresses_of_its_servers() {
    let names = [
        ("shop.weft.app".to_owned(), at(&["203.0.113.9", "10.0.0.4"])),
        ("main--shop.weft.page".to_owned(), at(&["2606:4700::1", "fd00::1", "127.0.0.1"])),
        ("blog.weft.app".to_owned(), at(&["192.168.1.2"])),
    ];
    let wanted = wanted_zone(names.clone(), OURS, false);
    // 203.0.113.0/24 is documentation space, which is not the public internet either.
    assert_eq!(wanted, zone(&[("main--shop.weft.page", &["2606:4700::1"])]));
    let private = wanted_zone(names, OURS, true);
    assert_eq!(private["shop.weft.app"], at(&["203.0.113.9", "10.0.0.4"]));
    assert_eq!(private["blog.weft.app"], at(&["192.168.1.2"]));
}

#[test]
fn never_publishes_a_custom_domain_or_a_name_given_twice_apart() {
    let names = [
        ("www.storefront.example".to_owned(), at(&["1.1.1.1"])),
        ("shop.weft.app".to_owned(), at(&["1.1.1.1"])),
        ("SHOP.weft.app.".to_owned(), at(&["2606:4700::1"])),
    ];
    assert_eq!(wanted_zone(names, OURS, false), zone(&[("shop.weft.app", &["1.1.1.1", "2606:4700::1"])]));
}

#[test]
fn sets_what_is_missing_replaces_what_is_wrong_and_removes_what_is_gone() {
    let published = zone(&[
        ("shop.weft.app", &["1.1.1.1"]),
        ("blog.weft.app", &["8.8.8.8"]),
        ("old--shop.weft.page", &["1.1.1.1"]),
    ]);
    let wanted = zone(&[
        ("shop.weft.app", &["1.1.1.1"]),
        ("blog.weft.app", &["9.9.9.9"]),
        ("main--shop.weft.page", &["1.1.1.1"]),
    ]);
    let changes = zone_changes(&published, &wanted, OURS);
    let said: Vec<(&str, BTreeSet<IpAddr>)> =
        changes.iter().map(|c| (c.name.as_str(), c.addresses.clone())).collect();
    assert_eq!(
        said,
        [
            ("blog.weft.app", at(&["9.9.9.9"])),
            ("main--shop.weft.page", at(&["1.1.1.1"])),
            ("old--shop.weft.page", at(&[])),
        ]
    );
    assert!(changes[2].removes());
}

#[test]
fn leaves_a_published_name_outside_its_domains_alone() {
    let published = zone(&[("weft.app", &["1.1.1.1"]), ("mail.weft.app.example", &["1.1.1.1"])]);
    assert_eq!(zone_changes(&published, &Zone::new(), OURS), []);
}

#[test]
fn finishes_or_removes_a_name_published_at_no_address() {
    let published = zone(&[("shop.weft.app", &[]), ("gone.weft.app", &[]), ("mail.weft.app.example", &[])]);
    let changes = zone_changes(&published, &zone(&[("shop.weft.app", &["1.1.1.1"])]), OURS);
    let said: Vec<(&str, usize)> = changes.iter().map(|c| (c.name.as_str(), c.addresses.len())).collect();
    assert_eq!(said, [("gone.weft.app", 0), ("shop.weft.app", 1)]);
}

fn address() -> impl Strategy<Value = IpAddr> {
    prop_oneof![any::<[u8; 4]>().prop_map(IpAddr::from), any::<[u16; 8]>().prop_map(IpAddr::from)]
}

fn any_zone() -> impl Strategy<Value = Zone> {
    let name = prop_oneof![
        "[a-z]{1,4}\\.weft\\.app",
        "[a-z]{1,4}--[a-z]{1,3}\\.weft\\.page",
        "[a-z]{1,4}\\.example\\.com"
    ];
    proptest::collection::btree_map(name, proptest::collection::btree_set(address(), 0..3), 0..6)
}

proptest! {
    /// Applying the changes to what is published gives the wanted zone, whatever either holds, and touches
    /// nothing outside our domains.
    #[test]
    fn its_changes_bring_any_published_zone_to_the_wanted_one(published in any_zone(), wanted in any_zone()) {
        let wanted = wanted_zone(wanted, OURS, true);
        let mut applied = published.clone();
        for change in zone_changes(&published, &wanted, OURS) {
            prop_assert!(OURS.holds(&change.name));
            if change.removes() {
                applied.remove(&change.name);
            } else {
                applied.insert(change.name, change.addresses);
            }
        }
        prop_assert!(zone_changes(&applied, &wanted, OURS).is_empty(), "a second pass changes nothing");
        let (ours, theirs): (Zone, Zone) = applied.into_iter().partition(|(name, _)| OURS.holds(name));
        prop_assert_eq!(ours, wanted);
        let untouched: Zone = published.into_iter().filter(|(name, _)| !OURS.holds(name)).collect();
        prop_assert_eq!(theirs, untouched);
    }
}
