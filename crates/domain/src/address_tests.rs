use proptest::prelude::*;

use super::*;

/// An address from every block of IANA's special-purpose registries (IPv4 and IPv6, as of December 2026), with the
/// edges of the blocks people forget, and whether something on the public internet may be there. The two the registry
/// calls reachable inside a block kept for protocols (192.0.0.9, 2001:1::1) are anycast services, never a server of
/// anyone's, and are refused with their block.
const JUDGED: [(&str, bool); 78] = [
    ("1.1.1.1", true),
    ("93.184.216.34", true),
    ("0.0.0.0", false),
    ("0.1.2.3", false),
    ("9.255.255.255", true),
    ("10.0.0.0", false),
    ("10.1.2.3", false),
    ("10.255.255.255", false),
    ("11.0.0.0", true),
    ("100.63.255.255", true),
    ("100.64.0.0", false),
    ("100.64.0.1", false),
    ("100.127.255.255", false),
    ("100.128.0.0", true),
    ("127.0.0.1", false),
    ("127.255.255.255", false),
    ("169.253.255.255", true),
    ("169.254.169.254", false),
    ("172.15.255.255", true),
    ("172.16.0.1", false),
    ("172.31.255.255", false),
    ("172.32.0.0", true),
    ("192.0.0.1", false),
    ("192.0.0.8", false),
    ("192.0.0.9", false),
    ("192.0.0.10", false),
    ("192.0.0.170", false),
    ("192.0.0.192", false),
    ("192.0.1.0", true),
    ("192.0.2.1", false),
    ("192.31.196.1", true),
    ("192.52.193.1", true),
    ("192.88.99.1", false),
    ("192.168.0.1", false),
    ("192.175.48.1", true),
    ("198.17.255.255", true),
    ("198.18.0.1", false),
    ("198.19.255.255", false),
    ("198.20.0.0", true),
    ("198.51.100.1", false),
    ("203.0.113.1", false),
    ("223.255.255.255", true),
    ("224.0.0.1", false),
    ("239.255.255.255", false),
    ("240.0.0.1", false),
    ("255.255.255.255", false),
    ("2606:4700:4700::1111", true),
    ("2a01:4f8::1", true),
    ("::", false),
    ("::1", false),
    // An IPv4 address in the first form IPv6 had for it, given up: nothing is reached so.
    ("::1.1.1.1", false),
    ("::ffff:1.1.1.1", true),
    ("::ffff:127.0.0.1", false),
    ("::ffff:169.254.169.254", false),
    ("::ffff:0:1.1.1.1", false),
    ("64:ff9b::1.1.1.1", true),
    ("64:ff9b::a9fe:a9fe", false),
    ("64:ff9b::a00:5", false),
    ("64:ff9b:1::1.1.1.1", false),
    ("100::1", false),
    ("100:0:0:1::1", false),
    ("2001::1", false),
    ("2001:1::1", false),
    ("2001:2::1", false),
    ("2001:3::1", false),
    ("2001:4:112::1", false),
    ("2001:20::1", false),
    ("2001:30::1", false),
    ("2001:200::1", true),
    ("2001:db8::1", false),
    ("2002:0101:0101::1", true),
    ("2002:0a00:0005::1", false),
    ("2620:4f:8000::1", true),
    ("3fff::1", false),
    ("5f00::1", false),
    ("fd00::1", false),
    ("fe80::1", false),
    ("fec0::1", false),
];

#[test]
fn knows_the_public_internet_from_everything_else() {
    let wrong: Vec<&str> = JUDGED
        .iter()
        .filter(|(ip, public)| is_public(ip.parse().unwrap()) != *public)
        .map(|(ip, _)| *ip)
        .collect();
    assert!(wrong.is_empty(), "judged the other way: {wrong:?}");
    assert!(!is_public("ff02::1".parse().unwrap()), "multicast");
}

/// Every IPv6 address that carries `v4` in a way some network translates back to it.
fn written_as_v6(v4: Ipv4Addr) -> [Ipv6Addr; 3] {
    let bits = u128::from(v4.to_bits());
    let block = |text: &str| text.parse::<Ipv6Addr>().unwrap().to_bits();
    [
        v4.to_ipv6_mapped(),
        Ipv6Addr::from_bits(block("64:ff9b::") | bits),
        Ipv6Addr::from_bits(block("2002::") | (bits << 80) | 1),
    ]
}

proptest! {
    /// The standard library's own judgements, which know fewer blocks: whatever one of them refuses, so do we.
    #[test]
    fn refuses_whatever_the_standard_library_calls_local(bits: u32) {
        let ip = Ipv4Addr::from_bits(bits);
        let local = ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified()
            || ip.is_broadcast() || ip.is_multicast() || ip.is_documentation();
        prop_assert!(!(local && is_public(ip.into())), "{ip}");
    }

    /// An address is judged the same however it is written.
    #[test]
    fn judges_an_ipv4_address_carried_in_ipv6_as_itself(
        v4 in prop_oneof![any::<u32>(), 0x0a00_0000u32..0x0b00_0000, 0xa9fe_0000u32..0xa9ff_0000, 0x7f00_0000u32..0x8000_0000],
    ) {
        let v4 = Ipv4Addr::from_bits(v4);
        for v6 in written_as_v6(v4) {
            prop_assert_eq!(is_public(v6.into()), is_public(v4.into()), "{} for {}", v6, v4);
        }
    }

    /// Nothing outside the space IANA gives out is public, save the one block that is another way to write IPv4.
    #[test]
    fn refuses_all_ipv6_outside_the_global_space(bits: u128) {
        let ip = Ipv6Addr::from_bits(bits);
        prop_assume!(bits >> 125 != 1 && carried(ip).is_none());
        prop_assert!(!is_public(ip.into()), "{ip}");
    }
}
