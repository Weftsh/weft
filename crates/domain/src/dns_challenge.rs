//! ACME's DNS-01 challenges as Weft publishes them (decision 0101): a TXT record at `_acme-challenge.` and the
//! name a certificate proves, holding a value the authority checks. Several servers may prove the same name at
//! once, each with a value of its own, so a challenge name holds a set of values, and a publisher is brought to
//! the wanted set one value at a time (`specs/tla/DnsChallenges.tla`).

use std::collections::{BTreeMap, BTreeSet};

use crate::base64url;

/// The TXT values published at each challenge name, by name (lowercase, with no final dot).
pub type Challenges = BTreeMap<String, BTreeSet<String>>;

/// The label in front of the name a DNS-01 challenge proves (RFC 8555, section 8.4).
pub const CHALLENGE_LABEL: &str = "_acme-challenge";

/// How many bytes a challenge's value writes: the SHA-256 digest of the key authorization.
const DIGEST_BYTES: usize = 32;

/// The challenge name for a certificate of `proved`: a wildcard proves the name it stands under.
#[must_use]
pub fn challenge_name(proved: &str) -> String {
    let name = proved.trim().trim_end_matches('.').to_ascii_lowercase();
    let name = name.strip_prefix("*.").unwrap_or(&name);
    format!("{CHALLENGE_LABEL}.{name}")
}

/// Whether `name` is a challenge name: the label, then a name of at least two labels of letters, digits and
/// hyphens, lowercase and with no final dot, as the names publishers keep are.
#[must_use]
pub fn is_challenge_name(name: &str) -> bool {
    let Some(proved) = name.strip_prefix(CHALLENGE_LABEL).and_then(|rest| rest.strip_prefix('.')) else {
        return false;
    };
    let labels: Vec<&str> = proved.split('.').collect();
    let fits = |label: &&str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    labels.len() >= 2 && name.len() <= 253 && labels.iter().all(fits)
}

/// Whether `value` is one a DNS-01 challenge publishes: a SHA-256 digest in base64url with no padding. Nothing
/// else reaches a TXT record, so no value can carry quotes, spaces or anything a provider would read as more.
#[must_use]
pub fn is_challenge_value(value: &str) -> bool {
    value.len() == 43 && base64url::decode(value).is_some_and(|bytes| bytes.len() == DIGEST_BYTES)
}

/// One step towards the wanted challenges: `value` added at `name`, or taken away from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChallengeChange {
    pub name: String,
    pub value: String,
    pub adds: bool,
}

/// What brings `published` to `wanted`, one value at a time: every value wanted and not published added first,
/// then every value published and no longer wanted taken away. Never a name's values set whole, which would
/// take down a value stored after `wanted` was read while its authority checks it.
#[must_use]
pub fn challenge_changes(published: &Challenges, wanted: &Challenges) -> Vec<ChallengeChange> {
    let missing = |from: &Challenges, against: &Challenges, adds: bool| {
        from.iter()
            .flat_map(|(name, values)| values.iter().map(move |value| (name, value)))
            .filter(|(name, value)| !against.get(*name).is_some_and(|there| there.contains(*value)))
            .map(|(name, value)| ChallengeChange { name: name.clone(), value: value.clone(), adds })
            .collect::<Vec<_>>()
    };
    let mut changes = missing(wanted, published, true);
    changes.extend(missing(published, wanted, false));
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(c: char) -> String {
        std::iter::repeat_n(c, 42).chain(std::iter::once('A')).collect()
    }

    fn challenges(entries: &[(&str, &[&str])]) -> Challenges {
        entries
            .iter()
            .map(|(name, values)| ((*name).to_owned(), values.iter().map(|v| (*v).to_owned()).collect()))
            .collect()
    }

    #[test]
    fn names_the_challenge_a_wildcard_and_a_single_name_prove() {
        assert_eq!(challenge_name("*.preview.test"), "_acme-challenge.preview.test");
        assert_eq!(challenge_name("Shop.Weft.Test."), "_acme-challenge.shop.weft.test");
    }

    #[test]
    fn knows_a_challenge_name_from_any_other() {
        for ours in ["_acme-challenge.preview.test", "_acme-challenge.main--shop.weft.test"] {
            assert!(is_challenge_name(ours), "{ours}");
        }
        let theirs = [
            "preview.test",
            "_acme-challenge.test",
            "_acme-challenge.preview.test.",
            "_acme-challenge.Preview.test",
            "_acme-challengex.preview.test",
            "x._acme-challenge.preview.test",
            "_acme-challenge.pre view.test",
            "_acme-challenge.-preview.test",
            "_acme-challenge..test",
        ];
        for name in theirs {
            assert!(!is_challenge_name(name), "{name}");
        }
    }

    #[test]
    fn takes_only_a_digest_as_a_value() {
        assert!(is_challenge_value(&value('x')));
        assert!(is_challenge_value("LoqXcYV8q5ONbJQxbmR7SCTNo3tiAXDfowyjxAjEuX0"));
        for not in ["", "short", "\"quoted\"", &format!("{} ", value('x')), &value('x').replace('x', "+")] {
            assert!(!is_challenge_value(not), "{not:?}");
        }
    }

    #[test]
    fn adds_what_is_missing_before_taking_away_what_is_no_longer_wanted() {
        let (a, b, c) = (value('a'), value('b'), value('c'));
        let published = challenges(&[("_acme-challenge.preview.test", &[a.as_str(), b.as_str()])]);
        let wanted = challenges(&[
            ("_acme-challenge.preview.test", &[b.as_str(), c.as_str()]),
            ("_acme-challenge.weft.test", &[a.as_str()]),
        ]);
        let change =
            |name: &str, value: &str, adds| ChallengeChange { name: name.into(), value: value.into(), adds };
        assert_eq!(
            challenge_changes(&published, &wanted),
            [
                change("_acme-challenge.preview.test", &c, true),
                change("_acme-challenge.weft.test", &a, true),
                change("_acme-challenge.preview.test", &a, false),
            ]
        );
        assert!(challenge_changes(&wanted, &wanted).is_empty());
    }
}
