use proptest::prelude::*;

use super::*;
use crate::custom_domain::is_hostname;

#[path = "log_line_encoded_tests.rs"]
mod encoded;

/// Hexadecimal as long as a session's or a signature's, made up.
const HEX: &str = "00112233445566778899aabbccddeeff";

fn line(message: &str, fields: Vec<(&str, FieldValue)>) -> LogLine {
    LogLine {
        at: Timestamp::from_millis(1_766_000_000_000),
        level: Level::Error,
        module: "weft_control_plane::http",
        release: "0.1.14",
        request_id: None,
        message: message.to_owned(),
        fields: fields.into_iter().map(|(name, value)| (name.to_owned(), value)).collect(),
    }
}

fn message(text: &str) -> String {
    line(text, Vec::new()).leaving().message().to_owned()
}

/// What leaves of the field `name` when it holds `text`.
fn field(name: &str, text: &str) -> Option<String> {
    let left = line("", vec![(name, FieldValue::Text(text.to_owned()))]).leaving();
    match left.fields() {
        [] => None,
        [(kept, FieldValue::Text(text))] if *kept == name => Some(text.clone()),
        other => panic!("{name} became {other:?}"),
    }
}

/// Holds each text to what comes out of it, in the message, in `error` and in another field of text.
fn becomes(cases: &[(&str, &str)]) {
    for (text, out) in cases {
        assert_eq!(message(text), *out, "the message {text:?}");
        assert_eq!(field("error", text).as_deref(), Some(*out), "`error` with {text:?}");
        assert_eq!(field("outcome", text).as_deref(), Some(*out), "`outcome` with {text:?}");
    }
}

#[test]
fn a_line_leaves_with_what_the_program_itself_says_of_it() {
    let mut said = line("could not store the report", vec![("attempt", FieldValue::Whole(3))]);
    said.request_id = Some("req_0123456789abcdef".to_owned());
    let left = said.leaving();
    assert_eq!(left.at(), Timestamp::from_millis(1_766_000_000_000));
    assert_eq!((left.level(), left.module()), (Level::Error, "weft_control_plane::http"));
    assert_eq!((left.release(), left.request_id()), ("0.1.14", Some("req_0123456789abcdef")));
    assert_eq!(left.message(), "could not store the report");
    assert_eq!(left.fields(), [("attempt", FieldValue::Whole(3))]);

    let mut asked = line("", Vec::new());
    asked.request_id = Some("ada@example.com".to_owned());
    assert_eq!(asked.leaving().request_id(), Some("[email]"), "a request id that is none is text");
}

#[test]
fn the_fields_on_the_list_leave_and_no_other() {
    let listed = "request_id method route status code id kind project revision deployment server team webhook delivery \
                  event attempt attempts outcome seconds bytes rows left_out loop error";
    for name in listed.split_whitespace() {
        assert_eq!(field(name, "ready").as_deref(), Some("ready"), "{name} is on the list");
    }
    assert_eq!(listed.split_whitespace().count(), FIELDS.len());
    let kept_back = "reason why version host domain login name repo branch path email value Error error. ";
    for name in kept_back.split(' ') {
        assert_eq!(field(name, "ready"), None, "{name:?} is not");
    }
}

#[test]
fn numbers_leave_as_they_are() {
    let fields = vec![
        ("status", FieldValue::Whole(503)),
        ("seconds", FieldValue::Fraction(1.5)),
        ("left_out", FieldValue::Flag(true)),
    ];
    assert_eq!(line("", fields.clone()).leaving().fields(), fields);
}

#[test]
fn a_field_with_only_one_of_wefts_ids_is_left_alone() {
    let longest = format!("team_gh_{}", "a".repeat(39));
    for id in ["prj_0123456789abcdef", "team_default", "team_gh_mona-lisa", &longest] {
        for name in HOLD_IDS {
            assert_eq!(field(name, id).as_deref(), Some(id), "{name}");
        }
    }
    assert_eq!(field("error", "rev_0123456789abcdef").as_deref(), Some("rev_0123456789abcdef"));
    // An id's letters, and a key all the same.
    for (key, out) in [(HEX, "[token]"), ("ghp_madeup", "[token]"), ("a_b.example", "[host]")] {
        assert_eq!(field("project", key).as_deref(), Some(out));
    }
    assert_eq!(field("error", &longest).as_deref(), Some("[token]"), "`error` holds text, not an id");
}

#[test]
fn what_is_quoted_is_replaced() {
    becomes(&[
        (r#"invalid type: string "hunter2", expected u64"#, "invalid type: string [quoted], expected u64"),
        ("no column `hunter2` in 'apps'", "no column [quoted] in [quoted]"),
        ("its server's report was lost", "its server's report was lost"),
        ("the servers' reports, 2's and é's", "the servers' reports, 2's and é's"),
        // An apostrophe in single quotes does not close them.
        ("said 'don't tell hunter2' twice", "said [quoted] twice"),
        // Two quotes in a row, as SQL writes one inside another.
        ("near 'it''s hunter2'", "near [quoted][quoted]"),
        (r#""ada"'hunter2'"#, "[quoted][quoted]"),
    ]);
}

#[test]
fn a_quote_that_is_not_closed_hides_the_rest_of_its_line() {
    becomes(&[
        ("cut \"hunter2 and more\nthe next line", "cut [quoted]\nthe next line"),
        ("cut `hunter2", "cut [quoted]"),
        ("cut 'hunter2 and it's more\nits server's", "cut [quoted]\nits server's"),
        // Which mark opens and which closes cannot be told, so nothing between them is shown.
        ("an odd \" here\nthen \"hunter2\" there\nand on", "an odd [quoted]\nand on"),
        ("over \"two\nlines hunter2\" there\nand on", "over [quoted]\nand on"),
        // Whether the mark after a backslash closes is up to who wrote it.
        (r#"string "a\"hunter2", expected"#, "string [quoted]"),
        (r#"in "C:\" the "hunter2" is"#, "in [quoted]"),
        (r#"string "a\\", expected"#, "string [quoted], expected"),
    ]);
}

#[test]
fn emails_are_replaced() {
    becomes(&[
        ("ada@example.com", "[email]"),
        ("Ada <ada+x@mail.example.co.uk>", "Ada <[email]>"),
        ("no account for o'neil@example.com.", "no account for [email]."),
        ("ada@example.com's invitation", "[email] invitation"),
        ("root@box refused, (ada@bücher.example)", "[email] refused, ([email])"),
        ("5 @ 3", "5 @ 3"),
        // As a URL writes it.
        ("no account ada%40example.com", "no account [email]"),
        ("GET /invites/ada%40example.com/accept failed", "GET [email] failed"),
        ("GET /invites?email=ada%40example.com&team=a: 404", "GET [email]: 404"),
        ("5 %40 3, 40% of 100%", "5 %40 3, 40% of 100%"),
    ]);
}

#[test]
fn addresses_are_replaced_with_or_without_a_port() {
    becomes(&[
        ("203.0.113.7", "[address]"),
        ("203.0.113.7:5432", "[address]"),
        ("2001:db8::1", "[address]"),
        ("[2001:db8::1]:443", "[address]"),
        ("::ffff:203.0.113.7", "[address]"),
        ("dial 203.0.113.7:5432: refused by [::1].", "dial [address]: refused by [address]."),
        ("2001:db8:0:0:0:0:0:1 and fe80::1%eth0", "[address] and [address]"),
        ("[fe80::1%eth0]:22, 2001:db8::", "[address], [address]"),
        ("peer=203.0.113.7/24 tcp:203.0.113.7:80", "peer=[address]/24 tcp:[address]"),
        ("dead::beef is one, 203.0.113.7's too", "[address] is one, [address] too"),
        ("at 12:34:56 std::fs of 0.1.14 took 3...", "at 12:34:56 std::fs of 0.1.14 took 3..."),
    ]);
}

#[test]
fn urls_are_replaced_whole() {
    becomes(&[
        ("postgres://weft:p%40ss@db.example.com/weft?x=1", "[url]"),
        ("https://shop.example.com/a?token=b", "[url]"),
        ("GET (https://shop.example.com/a) failed", "GET ([url] failed"),
        ("https://shop.example.com/?q='a hunter2' failed", "[url] failed"),
        ("jdbc:postgresql://db/weft", "jdbc:[url]"),
    ]);
}

#[test]
fn host_names_are_replaced() {
    becomes(&[
        ("shop.example.com", "[host]"),
        ("SHOP.Example.com.", "[host]."),
        ("xn--bcher-kva.example", "[host]"),
        ("shop.example.com's certificate", "[host] certificate"),
        ("bücher.example, _acme-challenge.shop.example", "[host], [host]"),
        ("пример.xn--p1ai:443 shop.example.com-2", "[host]:443 [host]"),
        // In doubt, more.
        ("panicked at src/main.rs:7", "panicked at src/[host]:7"),
        ("release 0.1.14 took 0.5ms of v1.2.3...", "release 0.1.14 took 0.5ms of v1.2.3..."),
    ]);
}

#[test]
fn what_is_shaped_like_a_key_is_replaced() {
    // In two parts, so that nothing here looks like a key to what looks for them in the repository.
    let github = concat!("gh", "p_madeupmadeup");
    let jwt = concat!("ey", "JhbGciOiJub25lIn0.ey", "JzdWIiOiIxIn0.bWFkZXVw");
    for key in
        [github, jwt, "wsa1.team_a.srv_1.00ff", "wak1.team_a.prj_1.00ff", "phc_madeup", "github_pat_made_up"]
    {
        assert_eq!(message(key), "[token]");
        assert_eq!(message(&format!("key={key}. Then")), "key=[token]. Then", "{key}");
    }
    let hex = format!("{HEX} {HEX}{HEX}");
    let base64 = "bWFkZXVwL21hZGV1cCttYWRldXA/bQ== bWFkZXVwX21hZGV1cC1tYWRldXBfbWFkZXVw";
    becomes(&[
        ("Authorization: Bearer hunter2", "Authorization: Bearer [token]"),
        ("bearer: a.b,c next", "bearer: [token] next"),
        ("Cookie: __Host-weft_session=hunter2; a=1", "Cookie: __Host-weft_session=[token]; a=1"),
        ("weft_session=hunter2 WEFT_TOKEN=hunter2", "weft_session=[token] WEFT_TOKEN=[token]"),
        (&hex, "[token] [token]"),
        (&base64.replace('?', "/"), "[token] [token]"),
        (&format!("sha {}", &HEX[..31]), &format!("sha {}", &HEX[..31])),
    ]);
}

#[test]
fn a_credential_is_replaced_whatever_the_word_before_it_is_part_of() {
    becomes(&[
        ("GET /x?as=ada%40example.com&auth=Bearer hunter2", "GET [email] [token]"),
        ("GET /x?as=ada@example.com&auth=Bearer hunter2", "GET [email] [token]"),
        ("sent for ada%40example.com:Bearer hunter2", "sent for [email] [token]"),
        ("GET https://shop.example.com/?auth=Bearer hunter2", "GET [url] [token]"),
        ("weft_auth=Bearer hunter2", "weft_auth=[token] [token]"),
        ("bearer: Bearer hunter2", "bearer: [token]"),
        // What a setting holds goes on where an email cannot.
        ("ada%40example.com&WEFT_KEY=hunt(hunter2 next", "[email] next"),
        ("ada@example.com&WEFT_KEY=hunt(hunter2 next", "[email] next"),
        // And an email starts before what a credential does.
        ("ada&bearer=x@example.com", "[email]"),
        ("ada&weft_a=x@example.com", "[email]"),
    ]);
}

#[test]
fn a_long_text_is_cut_once_it_is_clean_and_never_inside_a_character() {
    let long = "é ".repeat(501);
    assert_eq!(message(&long), "é ".repeat(500));
    assert_eq!(field("error", &long), Some("é ".repeat(500)));
    // The cut is after the cleaning, so an address is never cut into what no longer looks like one.
    let across = format!("{}203.0.113.7", "a ".repeat(496));
    assert_eq!(message(&across), format!("{}[address", "a ".repeat(496)));
    // Nor does it make a name of what was none, which would then be there to read.
    let made = format!("{}v1.2a.3b", "a ".repeat(498));
    assert_eq!(message(&message(&made)), message(&made));
}

#[test]
fn a_text_with_a_quote_on_each_of_its_lines_is_cleaned_in_one_go() {
    // Looked for from each quote on, the mark that ends it would take minutes here.
    let lines = " 'a\n".repeat(200_000);
    assert_eq!(message(&lines).chars().count(), MOST_CHARS);
}

/// The processor time this thread has had, in hundredths of a second. Unlike a clock it stands still while others run.
#[cfg(target_os = "linux")]
fn worked() -> u64 {
    let stat = std::fs::read_to_string("/proc/thread-self/stat").expect("Linux says what a thread has had");
    // The thread's name comes first, in brackets, and may hold a space. `utime` and `stime` are the 12th and 13th after it.
    let (_, after) = stat.rsplit_once(") ").expect("a name in brackets");
    after.split(' ').skip(11).take(2).map(|ticks| ticks.parse::<u64>().expect("a number")).sum()
}

#[cfg(target_os = "linux")]
#[test]
fn a_long_line_is_cleaned_in_time_that_grows_with_its_length() {
    // Each mark a rule looks for and each word it reads, over and over. A rule that reads on to the end of the line, or to
    // the next space, before it knows that it has to does many times the work over some of them.
    let pieces = [
        "\"a\" ",
        "a=a&",
        "'",
        "`",
        "\"",
        "\\\"",
        "bearer ",
        "bearer/",
        "aaaaaa:",
        "weft_a=",
        "a@",
        "a%40",
        "1.",
        "a:",
        "://",
        "%22",
        "%22a%22 ",
        "a%27 ",
        "%20",
        "bearer%20",
        "%3D",
        "weft_a%3D",
        "aaaaaa%3A",
        "00112233445566778899aabbccddeeff'",
    ];
    // The same text as one line and as eight. Side by side, so that a rule that is slow on many of them fails soon.
    let work = |piece: &str, lines: usize| {
        let line = piece.repeat(64_000 / lines / piece.len());
        let before = worked();
        (0..lines).for_each(|_| drop(message(&line)));
        worked() - before
    };
    let slow: Vec<_> = std::thread::scope(|scope| {
        let each = pieces.map(|piece| scope.spawn(move || (piece, work(piece, 8), work(piece, 1))));
        let worked = each.into_iter().map(|cleaned| cleaned.join().expect("cleaned"));
        // As much work when it grows with the length, and eight times as much when with its square.
        worked.filter(|(_, eight, one)| *one > 3 * eight).collect()
    });
    assert!(slow.is_empty(), "the work for eight lines, and for one as long as all of them: {slow:?}");
}

/// Text made of what the rules look at, so that they meet: any text rarely has two of them side by side.
fn tangled() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        any::<char>().prop_map(String::from),
        "[ \n'\"`\\\\@:./=_\\[\\]%-]{1,3}",
        "[a-f0-9:.]{1,9}",
        prop::sample::select(vec![
            "ada@example.com",
            "203.0.113.7",
            "::",
            "https://",
            "shop.example",
            "ghp_",
            "wsa1.",
            "Bearer ",
            "weft_a=",
            "[token]",
            "[host]",
            "'s ",
            "std::fs",
            "%22",
            "%27",
            "%20",
            "%3A",
            "%3d",
            "xn--a",
            "\0",
            "\u{200b}",
            HEX,
        ])
        .prop_map(str::to_owned),
    ];
    // Now and then long enough to be cut.
    (prop::collection::vec(piece, 0..24), prop_oneof![9 => Just(0..1_usize), 1 => Just(960..1_000)])
        .prop_flat_map(|(pieces, padding)| (Just(pieces.concat()), padding))
        .prop_map(|(text, padding)| "é".repeat(padding) + &text)
}

fn any_text() -> impl Strategy<Value = String> {
    prop_oneof![1 => any::<String>(), 3 => tangled()]
}

/// An email address, an IP address, a URL or a host's name.
fn told() -> impl Strategy<Value = String> {
    let name = || "([a-zA-Z0-9]([a-zA-Z0-9-]{0,8}[a-zA-Z0-9])?\\.){1,3}[a-zA-Z]{2,8}";
    let v6 = any::<u128>().prop_map(|bits| core::net::Ipv6Addr::from(bits).to_string());
    let short_v6 = any::<u16>().prop_map(|bits| core::net::Ipv6Addr::from(u128::from(bits)).to_string());
    let v4 = any::<u32>().prop_map(|bits| core::net::Ipv4Addr::from(bits).to_string());
    let ip = prop_oneof![v4.clone(), v6.clone(), short_v6.clone(), v6.prop_map(|ip| format!("[{ip}]"))];
    prop_oneof![
        name().prop_filter("a host's name", |name| is_hostname(name)),
        ("[a-z0-9.+_'-]{0,8}[a-z0-9]", "@|%40", name())
            .prop_map(|(who, mark, at)| format!("{who}{mark}{at}")),
        ip,
        (v4, any::<u16>()).prop_map(|(ip, port)| format!("{ip}:{port}")),
        (short_v6, any::<u16>()).prop_map(|(ip, port)| format!("[{ip}]:{port}")),
        ("[a-z][a-z0-9+]{1,7}", "([a-z]{1,5}:[!-~]{0,9}@)?", name(), "(/[!-~]{0,12})?")
            .prop_map(|(scheme, user, at, rest)| format!("{scheme}://{user}{at}{rest}")),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn any_text_is_cleaned_and_cleaning_it_again_changes_nothing(text in any_text()) {
        let once = message(&text);
        prop_assert!(once.chars().count() <= MOST_CHARS);
        prop_assert_eq!(message(&once), once);
    }

    #[test]
    fn what_names_a_person_or_a_place_is_never_in_what_comes_out(
        before in any_text(), told in told(), after in any_text(),
    ) {
        let once = message(&format!("{before} {told} {after}"));
        prop_assert!(!once.contains(&told), "{told:?} is in {once:?}");
    }

    #[test]
    fn a_credential_after_what_names_a_person_or_a_place_is_never_in_what_comes_out(
        before in any_text(), told in told(), between in "[&?/:;, ](auth=)?", word in "(B|b)earer[:=]{0,2} |WEFT_A=[(<]?",
    ) {
        let once = message(&format!("{before} {told}{between}{word}hunter2"));
        prop_assert!(!once.contains("hunter2"), "{once:?}");
    }
}
