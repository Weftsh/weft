use super::*;

fn at(addresses: &[&str]) -> Vec<IpAddr> {
    addresses.iter().map(|a| a.parse().unwrap()).collect()
}

fn reached(addresses: &[&str]) -> BTreeSet<IpAddr> {
    at(addresses).into_iter().collect()
}

fn resolved(aliases: &[&str], addresses: &[&str]) -> Resolved {
    Resolved { aliases: aliases.iter().map(|a| (*a).to_owned()).collect(), addresses: at(addresses) }
}

#[test]
fn a_domain_whose_cname_names_production_points_at_production_wherever_it_runs() {
    let production = reached(&["95.217.0.10"]);
    let found = resolved(&["Shop.Weft.SH."], &["95.217.0.10"]);
    assert_eq!(pointing(&found, "shop.weft.sh", &production), Pointing::Production(at(&["95.217.0.10"])));
}

#[test]
fn a_domain_whose_cname_names_production_before_it_runs_points_at_production_with_nothing_to_ask() {
    let found = resolved(&["shop.weft.sh"], &[]);
    assert_eq!(pointing(&found, "shop.weft.sh", &BTreeSet::new()), Pointing::Production(Vec::new()));
}

#[test]
fn a_domain_at_an_address_production_is_reached_at_points_at_production_and_only_there_is_asked() {
    let production = reached(&["95.217.0.10", "95.217.0.11"]);
    let found = resolved(&[], &["95.217.0.11", "198.51.100.7"]);
    assert_eq!(pointing(&found, "shop.weft.sh", &production), Pointing::Production(at(&["95.217.0.11"])));
}

#[test]
fn a_domain_with_no_record_points_nowhere() {
    assert_eq!(pointing(&Resolved::default(), "shop.weft.sh", &reached(&["95.217.0.10"])), Pointing::Nowhere);
}

#[test]
fn a_domain_still_at_vercel_names_vercel_by_its_cname_or_its_address() {
    let production = reached(&["95.217.0.10"]);
    let by_name = resolved(&["cname.vercel-dns.com."], &["76.76.21.98"]);
    assert_eq!(
        pointing(&by_name, "shop.weft.sh", &production),
        Pointing::Elsewhere("Vercel (cname.vercel-dns.com)".to_owned())
    );
    let per_project = resolved(&["d1a2b3c4e5f6.vercel-dns-017.com"], &["216.198.79.65"]);
    assert_eq!(
        pointing(&per_project, "shop.weft.sh", &production),
        Pointing::Elsewhere("Vercel (d1a2b3c4e5f6.vercel-dns-017.com)".to_owned())
    );
    let apex = resolved(&[], &["76.76.21.21"]);
    assert_eq!(
        pointing(&apex, "shop.weft.sh", &production),
        Pointing::Elsewhere("Vercel (76.76.21.21)".to_owned())
    );
}

#[test]
fn a_domain_somewhere_else_names_what_its_cname_names_or_its_addresses() {
    let production = reached(&["95.217.0.10"]);
    let alias = resolved(&["shop.netlify.app", "lb.netlify.com"], &["198.51.100.7"]);
    assert_eq!(
        pointing(&alias, "shop.weft.sh", &production),
        Pointing::Elsewhere("shop.netlify.app".to_owned())
    );
    let addresses = resolved(&[], &["198.51.100.7", "198.51.100.8"]);
    assert_eq!(
        pointing(&addresses, "shop.weft.sh", &production),
        Pointing::Elsewhere("198.51.100.7, 198.51.100.8".to_owned())
    );
    let look_alike = resolved(&["vercel-dns.com.evil.example", "notvercel-dns.com"], &[]);
    assert!(
        matches!(pointing(&look_alike, "shop.weft.sh", &production), Pointing::Elsewhere(at) if !at.starts_with("Vercel")),
        "only Vercel's own names are Vercel"
    );
}

#[test]
fn a_domain_cloudflare_proxies_points_at_cloudflare_and_production_is_what_is_asked() {
    let production = reached(&["95.217.0.10"]);
    let proxied = resolved(&[], &["104.21.48.1", "172.67.150.2", "2606:4700:3030::6815:3001"]);
    assert_eq!(pointing(&proxied, "shop.weft.sh", &production), Pointing::Cloudflare(at(&["95.217.0.10"])));
    let flattened = resolved(&["shop.example.com.cdn.cloudflare.net"], &["104.21.48.1"]);
    assert_eq!(pointing(&flattened, "shop.weft.sh", &production), Pointing::Cloudflare(at(&["95.217.0.10"])));
    assert_eq!(pointing(&proxied, "shop.weft.sh", &BTreeSet::new()), Pointing::Cloudflare(Vec::new()));
}

#[test]
fn a_domain_partly_at_cloudflare_or_naming_production_is_not_taken_as_through_cloudflare() {
    let production = reached(&["95.217.0.10"]);
    let mixed = resolved(&[], &["104.21.48.1", "198.51.100.7"]);
    assert_eq!(
        pointing(&mixed, "shop.weft.sh", &production),
        Pointing::Elsewhere("104.21.48.1, 198.51.100.7".to_owned())
    );
    let named = resolved(&["shop.weft.sh"], &["104.21.48.1"]);
    assert_eq!(pointing(&named, "shop.weft.sh", &production), Pointing::Production(at(&["95.217.0.10"])));
}

#[test]
fn names_for_tests_and_local_networks_and_addresses_can_have_no_public_certificate() {
    for host in
        ["www.shop.example", "shop.test", "app.localhost", "printer.local", "db.internal", "x.invalid"]
    {
        assert!(!can_have_public_certificate(host), "{host}");
    }
    assert!(!can_have_public_certificate("95.217.0.10"));
    assert!(!can_have_public_certificate("localhost"));
    assert!(can_have_public_certificate("www.shop.co.uk"));
}

#[test]
fn only_public_addresses_are_asked_unless_the_operator_publishes_private_ones() {
    assert_eq!(to_ask(&at(&["10.0.0.5", "95.217.0.10"]), false), Ok("95.217.0.10".parse().unwrap()));
    assert_eq!(
        to_ask(&at(&["10.0.0.5"]), false),
        Err("it points at 10.0.0.5, a private address, which the control plane does not connect to"
            .to_owned())
    );
    assert_eq!(to_ask(&at(&["10.0.0.5"]), true), Ok("10.0.0.5".parse().unwrap()));
    assert_eq!(to_ask(&[], true), Err("production runs on no server yet".to_owned()));
}

#[test]
fn each_status_says_what_it_means_and_reads_back_from_its_word_and_detail() {
    let all = [
        DomainStatus::Waiting,
        DomainStatus::Elsewhere { at: "Vercel (cname.vercel-dns.com)".to_owned() },
        DomainStatus::Certificate { why: "the certificate is for another name".to_owned() },
        DomainStatus::Live,
        DomainStatus::Http,
        DomainStatus::Unchecked { why: "it took too long".to_owned() },
        DomainStatus::Cloudflare { why: None },
        DomainStatus::Cloudflare { why: Some("the certificate is for another name".to_owned()) },
    ];
    for status in &all {
        assert_eq!(DomainStatus::from_word(status.word(), status.detail()).as_ref(), Some(status));
        assert!(status.said().ends_with('.'), "{}", status.said());
    }
    assert_eq!(all[1].said(), "It points at Vercel (cname.vercel-dns.com): change it to the record shown.");
    assert_eq!(
        all[6].said(),
        "Through Cloudflare: it resolves to Cloudflare, which Weft cannot see past, and production serves a valid \
         certificate for it, as Cloudflare's Full (strict) mode needs."
    );
    assert_eq!(
        all[7].said(),
        "Through Cloudflare: it resolves to Cloudflare, which Weft cannot see past, and production serves no \
         certificate for it yet (the certificate is for another name): Cloudflare's Full (strict) mode needs one, \
         so turn the proxy off until it is live."
    );
    assert_eq!(DomainStatus::from_word("cloudflare", Some("")), Some(DomainStatus::Cloudflare { why: None }));
    assert_eq!(DomainStatus::from_word("pending", None), None);
}

#[test]
fn a_routers_word_says_why_the_certificate_is_missing_and_replaces_nothing_else() {
    let said = |why: &str| why.to_owned();
    let elsewhere = DomainStatus::Elsewhere { at: said("Vercel (cname.vercel-dns.com)") };
    let unchecked = DomainStatus::Unchecked { why: said("it took too long") };
    let proxied = DomainStatus::Cloudflare { why: None };
    for status in
        [DomainStatus::Waiting, elsewhere, DomainStatus::Live, DomainStatus::Http, unchecked, proxied]
    {
        assert_eq!(status.clone().explained_by(Some("rateLimited")), status);
    }
    let certificate = |why: &str| DomainStatus::Certificate { why: said(why) };
    let cloudflare = |why: &str| DomainStatus::Cloudflare { why: Some(said(why)) };
    assert_eq!(certificate("it timed out").explained_by(Some("rateLimited")), certificate("rateLimited"));
    assert_eq!(cloudflare("it timed out").explained_by(Some("rateLimited")), cloudflare("rateLimited"));
    assert_eq!(certificate("it timed out").explained_by(None), certificate("it timed out"));
}
