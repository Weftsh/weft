//! What a URL has percent-encoded is read as what it writes.

use proptest::prelude::*;

use super::{any_text, becomes, message, still_tells};

/// `text` as a URL writes it: every mark that `kept` does not name, and what is not ASCII, as `%` and two digits.
fn encoded(text: &str, kept: &str, lower: bool) -> String {
    let written = |byte: u8| match char::from(byte) {
        c if c.is_ascii_alphanumeric() || kept.contains(c) => c.to_string(),
        _ if lower => format!("%{byte:02x}"),
        _ => format!("%{byte:02X}"),
    };
    text.bytes().map(written).collect()
}

/// Holds each text to what comes out of it, with the digits of what is encoded in upper case and in lower case.
fn becomes_in_either_case(cases: &[(&str, &str)]) {
    becomes(cases);
    let digits = ["%3A", "%3D", "%5B", "%5D", "%2B", "%2F", "%2C", "%C3%A9"];
    for (text, out) in cases {
        let lower = |text: &str| digits.iter().fold(text.to_owned(), |t, d| t.replace(d, &d.to_lowercase()));
        becomes(&[(&lower(text), &lower(out))]);
    }
}

#[test]
fn an_encoded_address_is_replaced() {
    becomes_in_either_case(&[
        ("ip=2001%3Adb8%3A%3A1", "ip=[address]"),
        ("GET /x?ip=2001%3Adb8%3A%3A1&a=b: 404", "GET /x?ip=[address]&a=b: 404"),
        ("ip=%5B2001%3Adb8%3A%3A1%5D%3A443", "ip=[address]"),
        ("ip=203.0.113.7%3A443", "ip=[address]"),
        ("ip=fe80%3A%3A1%25eth0", "ip=[address]"),
        ("at=12%3A34%3A56", "at=12%3A34%3A56"),
        // Decoded, the address would lose its first digits to the percent sign before it.
        ("load 50%203.0.113.7", "load 50%[address]"),
    ]);
}

#[test]
fn what_is_in_encoded_quotes_is_replaced() {
    for (mark, typed) in [("%22", '"'), ("%27", '\''), ("%60", '`')] {
        becomes_in_either_case(&[
            (&format!("q={mark}hunter2{mark}"), "q=[quoted]"),
            (&format!("q%3D{mark}hunter2{mark}&a=b"), "q%3D[quoted]&a=b"),
            (&format!("a%2C{mark}hunter2{mark}%2Cb"), "a%2C[quoted]%2Cb"),
            // One that is not closed, and what it hides: the rest of the line it is written in.
            (&format!("q={mark}hunter2 and more\nthe next line"), "q=[quoted]\nthe next line"),
            (&format!("q={mark}a%0Ahunter2"), "q=[quoted]"),
            // Written one way at one end and the other way at the other.
            (&format!("q={mark}hunter2{typed}"), "q=[quoted]"),
            (&format!("q={typed}hunter2{mark}"), "q=[quoted]"),
        ]);
    }
    becomes_in_either_case(&[
        ("its server%27s report, %C3%A9%27s too", "its server%27s report, %C3%A9%27s too"),
        ("q=%27don%27t tell hunter2%27 twice", "q=[quoted] twice"),
        // A typed quote holds what it held before.
        (r#"said "50%22 hunter2" ok"#, "said [quoted]"),
    ]);
}

#[test]
fn an_encoded_credential_is_replaced() {
    becomes_in_either_case(&[
        ("WEFT_TOKEN%3Dhunter2", "WEFT_TOKEN%3D[token]"),
        ("__Host-weft_session%3Dhunter2", "__Host-weft_session%3D[token]"),
        ("Bearer%20hunter2", "Bearer%20[token]"),
        ("Authorization%3A%20Bearer%20hunter2", "Authorization%3A%20Bearer%20[token]"),
        ("auth=bearer%3Dhunter2&a=b", "auth=bearer%3D[token]"),
        // Forty characters of base64, in parts that are each too short to be taken for a key.
        ("sig=bWFkZXVwL21h%2BZGV1cCttYWRl%2FdXAbWFkZXVw", "sig=[token]"),
    ]);
}

#[test]
fn a_mark_before_a_secret_does_not_take_away_the_word_that_tells_of_it() {
    for secret in [
        "GET /x?size=12%22&WEFT_TOKEN=%22hunter2%22: 404",
        "GET /x?size=12\"&WEFT_TOKEN=\"hunter2\": 404",
        "q=%22&h=Bearer %22hunter2%22",
        "a=%60&__Host-weft_session=%60hunter2",
        "connecting to ada:hunter2%22x@db.internal.example.com failed",
        "connecting to ada:hunter2%60x@db failed",
        "dsn=ada:hunter2%22@10.0.0.5 refused",
        "dsn=ada:hunter2%22x%40db refused",
        // The space in the quote does not end what the quote is part of.
        "GET https://shop.example/?q=\"a b\"&key=hunter2 failed",
        "GET https://shop.example/?q=%22a b%22&key=hunter2 failed",
        "WEFT_TOKEN=%22a b%22hunter2",
    ] {
        let out = message(secret);
        assert!(!out.contains("hunter2"), "{secret:?} leaves as {out:?}");
    }
}

#[test]
fn what_follows_a_key_or_an_address_leaves_whole_or_not_at_all() {
    let run = super::HEX;
    for (known, word) in [(run, "[token]"), ("ghp_abcdef012345", "[token]"), ("10.0.0.1", "[address]")] {
        for joined in ["%2F", "%2f", "%2B", "%2b", "%27", "/", "+", "'"] {
            for told in ["203.0.113.7", "10.0.0.5", "db.internal.example.com", "2001:db8::1"] {
                let out = message(&format!("sig={known}{joined}{told} refused"));
                let left = out.replace(word, "").replace("[address]", "").replace("[host]", "");
                assert!(
                    ["sig= refused".to_owned(), format!("sig={joined} refused")].contains(&left),
                    "{told:?} after {known:?} and {joined:?} leaves as {out:?}"
                );
            }
        }
    }
}

#[test]
fn a_zone_or_a_port_does_not_take_the_start_of_the_next_address() {
    becomes_in_either_case(&[
        ("from 10.0.0.1%25203.0.113.7.", "from [address]."),
        ("from [::1]:203.0.113.7.", "from [address]."),
        ("from fe80::1%eth0.100: refused", "from [address]: refused"),
        ("from 10.0.0.1'203.0.113.7", "from [address]"),
    ]);
}

#[test]
fn a_percent_sign_that_encodes_nothing_is_left_alone() {
    let plain =
        ["disk 93% full", "100%", "5%2", "5%é", "%+1", "%zz", "5%ff", "5%e2%82", "%%", "a%20b", "%C3%A9"];
    for text in plain {
        becomes(&[(text, text)]);
    }
    becomes(&[("50%22", "50[quoted]"), ("50%27", "50%27")]);
}

#[test]
fn a_line_that_is_told_by_neither_reading_alone_is_replaced() {
    // Drawn by a random test below: decoded, `%5B` is a bracket and no `Bearer` follows it, and as it is typed the space
    // in the quote ends what follows the `Bearer`.
    becomes(&[("ada@example.com%5Bearer %60a b%60hunter2%3At", "[email] [token]")]);
}

#[test]
fn a_percent_sign_before_a_word_does_not_take_its_first_letter_away() {
    becomes_in_either_case(&[
        ("load 5%5Bearer%20hunter2", "load 5%5Bearer%20[token]"),
        ("load 5%5bearer%3Dhunter2", "load 5%5bearer%3D[token]"),
        // The last byte of a character of two.
        ("load %C3%Bearer%20hunter2", "load %C3%Bearer%20[token]"),
        // The start of a key, and what is encoded in the rest of it.
        ("load %2eyJhbGci%2Bhunter2", "load %2[token]"),
        ("load 5%5dop_v1_0011%2Fhunter2", "load 5%5[token]"),
        ("a%5Bearer.example%5D", "a%[host]%5D"),
    ]);
    // Only in this case: `%3a` starts no key, and `%3d` before `op_v1_` does.
    becomes(&[
        ("load 5%3AKIA0011%2Fhunter2", "load 5%3[token]"),
        ("WEFT_TOKEN%3Dop_v1_0011 refused", "WEFT_TOKEN%3D[token] refused"),
    ]);
}

/// A mark that quotes, as it is typed and as a URL writes it, or none.
const MARK: &str = "([\"'`]|%22|%27|%60)?";
/// The same, or a whole quote with a space in it.
const AGAIN: &str = "([\"'`]|%22|%27|%60|\"a b\"|%22a b%22|%60a b%60)?";

fn told() -> impl Strategy<Value = String> {
    let v6 = |bits: u128| core::net::Ipv6Addr::from(bits).to_string();
    prop_oneof![
        any::<u128>().prop_map(v6),
        (1..=u16::MAX).prop_map(move |bits| v6(u128::from(bits))),
        any::<u32>().prop_map(|bits| core::net::Ipv4Addr::from(bits).to_string()),
        "[a-z0-9.+_'-]{0,8}[a-z0-9]@([a-z0-9é]{1,8}\\.){1,3}[a-z]{2,8}",
    ]
}

/// What a rule replaces, to put right before what another one does.
fn known() -> impl Strategy<Value = String> {
    prop_oneof![
        "[0-9a-f]{32,40}",
        "ghp_[a-zA-Z0-9]{1,12}",
        any::<u32>().prop_map(|bits| core::net::Ipv4Addr::from(bits).to_string()),
        "[a-z]{1,4}\\.[a-z]{2,4}",
        "[a-z]{1,4}@[a-z]{1,4}",
        "\"[a-z ]{0,4}\"",
        "https?://[a-z]{1,4}",
        "WEFT_A=[a-z]{1,4}",
    ]
}

/// What tells that a credential follows, starting with what can be a digit of an encoded byte.
fn told_of() -> impl Strategy<Value = String> {
    prop_oneof![
        ("Bearer |bearer%20|BEARER%3D", AGAIN).prop_map(|(word, again)| word + &again),
        "(eyJ|dop_v1_|AKIA)[a-z0-9]{1,9}(%2B|%2f)",
    ]
}

/// Up to two marks, each as it is typed or as a URL writes it, and an `s` that can follow an apostrophe.
fn joined() -> impl Strategy<Value = String> {
    let mark = ("[!-/:-@\\[-`{-~]", any::<bool>(), any::<bool>())
        .prop_map(|(mark, typed, lower)| if typed { mark } else { encoded(&mark, "", lower) });
    (prop::collection::vec(mark, 1..3), "s?").prop_map(|(marks, s)| marks.concat() + &s)
}

/// An address or a name, with the end of it that is left when another rule takes its start.
fn whole() -> impl Strategy<Value = (&'static str, &'static str)> {
    prop_oneof![Just(("203.0.113.7", ".113.7")), Just(("db.internal.example", ".example"))]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn what_names_a_person_or_a_place_is_never_in_what_comes_out_when_it_was_encoded(
        before in any_text(), told in told(), after in any_text(), kept in "(-_\\.~)?", lower in any::<bool>(),
    ) {
        let written = encoded(&told, &kept, lower);
        let once = message(&format!("{before} {written} {after}"));
        prop_assert!(!still_tells(&once, &before, &told, &after), "{told:?} is in {once:?}");
        prop_assert!(!still_tells(&once, &before, &written, &after), "{written:?} is in {once:?}");
    }

    #[test]
    fn a_credential_is_never_in_what_comes_out_whatever_mark_comes_before_it(
        before in any_text(), mark in MARK, between in "[a-z&?/:;, =]{0,4}",
        word in "Bearer |bearer%20|WEFT_A=|weft_a%3D|__Host-weft_session=", again in AGAIN, after in any_text(),
    ) {
        let once = message(&format!("{before}{mark}{between}{word}{again}hunter2{after}"));
        prop_assert!(!once.contains("hunter2"), "{once:?}");
    }

    #[test]
    fn a_credential_is_never_in_what_comes_out_when_a_percent_sign_takes_its_first_letter(
        before in any_text(), sign in "(%C3)?%[0-9a-fA-F]?", told in told_of(), after in any_text(),
    ) {
        let once = message(&format!("{before}{sign}{told}hunter2{after}"));
        prop_assert!(!once.contains("hunter2"), "{once:?}");
    }

    #[test]
    fn a_password_with_an_encoded_mark_in_it_is_never_in_what_comes_out(
        before in any_text(), mark in "%22|%27|%60", rest in "[a-z]{0,2}", at in "@|%40", after in any_text(),
    ) {
        let once = message(&format!("{before} ada:hunter2{mark}{rest}{at}db {after}"));
        prop_assert!(!once.contains("hunter2"), "{once:?}");
    }

    #[test]
    fn no_rule_takes_a_part_of_what_another_one_knows(
        before in any_text(), known in known(), joined in joined(), (told, part) in whole(), after in any_text(),
    ) {
        let once = message(&format!("{before} {known}{joined}{told} {after}"));
        prop_assert!(!once.contains(part), "{once:?}");
    }
}
