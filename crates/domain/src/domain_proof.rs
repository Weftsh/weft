//! The TXT record that proves a team owns a custom domain another team's project holds (decision 0182): named
//! `_weft.<domain>`, its value a tag of the team and the domain under the control plane's own key, so the same team
//! adding the same domain is shown the same record, the record names no team, and one team's record proves nothing
//! for another.

use crate::custom_domain::CustomDomain;
use crate::domain_record::name_in_zone;
use crate::ids::TeamId;

/// What the control plane's key is derived for, and the first line of every message it signs with it.
pub const PURPOSE: &str = "weft domain proof v1";

/// The label under the domain that holds the record.
const LABEL: &str = "_weft";

/// What the value says before its tag.
const PREFIX: &str = "weft-verify=";

/// How many bytes of the tag the value carries: 128 bits, as hex.
const TAG_BYTES: usize = 16;

/// What is signed for `team` to prove `domain`: the purpose, the team and the domain, a line each.
pub fn message(team: &TeamId, domain: &CustomDomain) -> Vec<u8> {
    format!("{PURPOSE}\n{team}\n{domain}").into_bytes()
}

/// The record to make at the DNS provider that keeps the domain's zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProofRecord {
    /// The whole name DNS is asked for: `_weft.www.shop.example`.
    pub host: String,
    /// Its name in its zone, as providers ask for it: `_weft.www` for www.shop.example, `_weft` for shop.example.
    pub name: String,
    /// The zone it goes in: the domain's registrable domain.
    pub zone: String,
    /// What it holds: `weft-verify=` and 32 hex characters.
    pub value: String,
}

impl ProofRecord {
    /// The record for `domain` from `tag`, the signature of [`message`]: none for a tag shorter than the value
    /// carries.
    pub fn new(domain: &CustomDomain, tag: &[u8]) -> Option<Self> {
        let tag = tag.get(..TAG_BYTES)?;
        let hex: String = tag.iter().map(|byte| format!("{byte:02x}")).collect();
        let name = match name_in_zone(domain) {
            "@" => LABEL.to_owned(),
            name => format!("{LABEL}.{name}"),
        };
        Some(Self {
            host: format!("{LABEL}.{domain}"),
            name,
            zone: domain.zone().to_owned(),
            value: format!("{PREFIX}{hex}"),
        })
    }

    /// Whether the TXT values DNS holds at the record's name include this one: each read whole, as its strings
    /// joined, its spaces and quotes around it ignored, as providers' forms add them, and its case ignored.
    pub fn found_in(&self, values: &[String]) -> bool {
        values.iter().any(|value| value.trim().trim_matches('"').trim().eq_ignore_ascii_case(&self.value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn domain(text: &str) -> CustomDomain {
        CustomDomain::parse(text, &[]).unwrap()
    }

    fn team(id: &str) -> TeamId {
        TeamId::parse(id).unwrap()
    }

    const TAG: [u8; 32] = [
        0x00, 0x01, 0x0a, 0xff, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80, 0x90, 0xa0, 0xb0, 0xc0, 0xd0,
        0xe0, 0xf0, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
    ];

    #[test]
    fn signs_the_purpose_the_team_and_the_domain_a_line_each() {
        assert_eq!(
            message(&team("team_shop"), &domain("www.shop.example")),
            b"weft domain proof v1\nteam_shop\nwww.shop.example"
        );
    }

    #[test]
    fn signs_something_else_for_another_team_or_another_domain() {
        let one = message(&team("team_shop"), &domain("www.shop.example"));
        assert_ne!(one, message(&team("team_squat"), &domain("www.shop.example")));
        assert_ne!(one, message(&team("team_shop"), &domain("shop.example")));
    }

    #[test]
    fn names_the_record_under_the_domain_and_in_its_zone() {
        let record = ProofRecord::new(&domain("www.shop.example"), &TAG).unwrap();
        assert_eq!(record.host, "_weft.www.shop.example");
        assert_eq!(record.name, "_weft.www");
        assert_eq!(record.zone, "shop.example");
        let apex = ProofRecord::new(&domain("shop.co.uk"), &TAG).unwrap();
        assert_eq!(
            (apex.host.as_str(), apex.name.as_str(), apex.zone.as_str()),
            ("_weft.shop.co.uk", "_weft", "shop.co.uk")
        );
    }

    #[test]
    fn carries_the_first_sixteen_bytes_of_the_tag_as_hex() {
        let record = ProofRecord::new(&domain("www.shop.example"), &TAG).unwrap();
        assert_eq!(record.value, "weft-verify=00010aff102030405060708090a0b0c0");
        assert_eq!(ProofRecord::new(&domain("www.shop.example"), &TAG[..16]), Some(record));
    }

    #[test]
    fn makes_no_record_from_a_tag_shorter_than_it_carries() {
        assert_eq!(ProofRecord::new(&domain("www.shop.example"), &TAG[..15]), None);
        assert_eq!(ProofRecord::new(&domain("www.shop.example"), &[]), None);
    }

    #[test]
    fn finds_its_value_among_the_names_txt_values_as_providers_write_it() {
        let record = ProofRecord::new(&domain("www.shop.example"), &TAG).unwrap();
        let found =
            |values: &[&str]| record.found_in(&values.iter().map(|v| (*v).to_owned()).collect::<Vec<_>>());
        assert!(found(&["weft-verify=00010aff102030405060708090a0b0c0"]));
        assert!(found(&["v=spf1 -all", " \"WEFT-VERIFY=00010AFF102030405060708090A0B0C0\" "]));
        assert!(!found(&[]));
        assert!(!found(&["weft-verify=00010aff102030405060708090a0b0c1"]));
        assert!(!found(&["weft-verify=00010aff102030405060708090a0b0c0 and more"]));
        assert!(!found(&["00010aff102030405060708090a0b0c0"]));
    }
}
