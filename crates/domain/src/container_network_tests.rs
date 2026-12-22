use super::*;
use crate::ip_net::IpNet;

fn passed(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

/// The routes refuse every link-local address but the network's own four, each once: none left out, none refused twice,
/// and the network's own (`169.254.1.0/30`: pasta's DNS at `.1`, the container at `.2`) never; each range narrower than
/// the network's, so the route to the network stays.
#[test]
fn refuses_every_link_local_address_but_the_networks_own() {
    let netmask: u32 = NETMASK.parse().unwrap();
    let ranges: Vec<(u32, u32)> = refused_routes()
        .0
        .iter()
        .filter(|range| range.starts_with("169.254."))
        .map(|range| range.split_once('/').unwrap())
        .map(|(address, prefix)| (u32::from(address.parse::<Ipv4Addr>().unwrap()), prefix.parse().unwrap()))
        .collect();
    assert_eq!(ranges.len(), 14);
    assert!(ranges.iter().all(|(_, prefix)| *prefix > netmask), "{ranges:?}");
    for address in u32::from(Ipv4Addr::new(169, 254, 0, 0))..=u32::from(Ipv4Addr::new(169, 254, 255, 255)) {
        let refused_by =
            ranges.iter().filter(|(start, prefix)| address >> (32 - prefix) == start >> (32 - prefix));
        let own = address >> 2 == u32::from(Ipv4Addr::new(169, 254, 1, 0)) >> 2;
        assert_eq!(refused_by.count(), usize::from(!own), "{}", Ipv4Addr::from(address));
    }
}

/// What a cloud's servers ask as they first boot, by cloud: every one is in a range the script refuses.
#[test]
fn refuses_every_clouds_metadata_service() {
    let (four, six) = refused_routes();
    let ranges: Vec<IpNet> = four.iter().chain(&six).map(|range| IpNet::parse(range).unwrap()).collect();
    for (cloud, address) in [
        ("DigitalOcean, Hetzner, Vultr, AWS, Google, Azure, Oracle, Akamai", "169.254.169.254"),
        ("AWS's containers", "169.254.170.2"),
        ("Scaleway", "169.254.42.42"),
        ("Alibaba", "100.100.100.200"),
        ("Azure's WireServer", "168.63.129.16"),
        ("AWS", "fd00:ec2::254"),
        ("AWS's containers", "fd00:ec2::23"),
        ("Google", "fd20:ce::254"),
        ("Oracle", "fd00:c1::a9fe:a9fe"),
        ("Akamai", "fd00:a9fe:a9fe::1"),
        ("Scaleway", "fd00:42::42"),
        ("Hetzner, OpenStack", "fe80::a9fe:a9fe"),
    ] {
        let address: IpAddr = address.parse().unwrap();
        assert!(ranges.iter().any(|range| range.contains(address)), "{cloud}: {address}");
    }
    let own: Vec<IpAddr> = ADDRESSES.iter().chain([&DNS]).map(|own| own.parse().unwrap()).collect();
    assert!(!ranges.iter().any(|range| own.iter().any(|own| range.contains(*own))), "never its own");
}

/// The script is the table's: each address in it is dropped by the firewall and refused by a route, each by the words
/// of its kind.
#[test]
fn the_script_refuses_what_the_table_names() {
    let script = refusing();
    let (firewall, routes) = script.split_once("| nft -f - && ").unwrap();
    let (four, six) = routes.split_once("ip -batch -").unwrap();
    let dropped = |kind: &str, address: &str| {
        let rule = firewall.split('\'').find(|rule| rule.starts_with(&format!("{kind} daddr {{ "))).unwrap();
        rule.ends_with(" } drop") && rule.split([' ', ',']).any(|word| word == address)
    };
    for refused in REFUSED {
        assert!(!refused.whose.is_empty() && !refused.why.is_empty());
        for address in refused.addresses.iter().filter(|address| **address != LINK_LOCAL) {
            let (kind, half) = if address.contains(':') { ("ip6", six) } else { ("ip", four) };
            assert!(half.split(' ').any(|word| word == *address), "{address}: {script}");
            assert!(dropped(kind, address), "{address}: {script}");
        }
    }
    assert!(four.contains(" 169.254.128.0/17 ") && dropped("ip", "169.254.128.0/17"), "{script}");
    assert!(six.ends_with("| ip -6 -batch -; }"), "{script}");
}

#[test]
fn gives_the_network_no_ipv6_address_where_the_kernel_has_none() {
    let six = addressing(true);
    assert!(six.ends_with(&["--address", "fd77:6566:7400::2"]), "{six:?}");
    let four = addressing(false);
    assert!(four.ends_with(&["--ipv4-only"]) && !four.contains(&"fd77:6566:7400::2"), "{four:?}");
}

#[test]
fn reaches_a_proxy_on_the_servers_loopback_by_its_port() {
    assert_eq!(on_loopback("http://127.0.0.1:3128/"), Some(3128));
    assert_eq!(on_loopback("http://user:secret@127.0.0.1:35517"), Some(35517));
    assert_eq!(on_loopback("http://localhost:8888"), Some(8888));
    assert_eq!(on_loopback("http://[::1]:3128"), Some(3128));
    assert_eq!(on_loopback("127.0.0.2:3128"), Some(3128), "no scheme: a host and port");
    assert_eq!(on_loopback("http://127.0.0.1"), Some(80), "the scheme's own port");
    assert_eq!(on_loopback("https://localhost/"), Some(443));
    assert_eq!(
        on_loopback("http://proxy.internal:3128"),
        None,
        "a proxy elsewhere is reached as anything else is"
    );
    assert_eq!(on_loopback("http://10.0.0.1:3128"), None);
    assert_eq!(on_loopback("http://127.0.0.1:notaport"), None);
    assert_eq!(on_loopback(""), None);
}

#[test]
fn forwards_out_only_the_proxies_and_what_it_is_handed_never_an_apps_port() {
    let settings = passed(&[
        ("HTTPS_PROXY", "http://127.0.0.1:35517"),
        ("https_proxy", "http://127.0.0.1:35517"),
        ("HTTP_PROXY", "http://127.0.0.1:20001"),
        ("NO_PROXY", "localhost:9999"),
        ("SSL_CERT_FILE", "/etc/ssl/127.0.0.1:443"),
        ("http_proxy", "http://proxy.example:8080"),
    ]);
    assert_eq!(outward(&settings, &[8080, 0]), vec![8080, 35517]);
    assert_eq!(outward(&[], &[]), Vec::<u16>::new());
}

#[test]
fn resolves_through_pasta_with_the_servers_search_domains() {
    let server = "# made by systemd-resolved\nnameserver 127.0.0.53\noptions edns0 trust-ad\nsearch example.internal\n";
    assert_eq!(resolver(server), "nameserver 169.254.1.1\noptions edns0 trust-ad\nsearch example.internal\n");
    assert_eq!(resolver(""), "nameserver 169.254.1.1\n");
}
