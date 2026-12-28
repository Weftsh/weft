use super::{in_every_layout, layouts, misled_by_layouts};
use crate::scan::strip_all_ts_comments;

#[path = "scan_edges_past_tests.rs"]
mod past;

const CALL: &str = "answersOf<T>(\"vps-size\", \"m\")";
const TOOL: &str = "\"vps-size\"";
const SERVER: &str = "server(zoe, { name: \"edge\", address: \"127.0.0.47\" })";
const NAME: &str = "\"edge\"";

/// The layouts asked of `read` in `piece` beyond the four that every piece is asked.
fn more(piece: &str, read: &str) -> Vec<(&'static str, String)> {
    let mut asked = layouts(piece, read);
    let of_all: Vec<_> = asked.drain(..4).map(|(layout, _)| layout).collect();
    assert_eq!(of_all, ["next line", "block comment", "line comment", "by a name"]);
    asked
}

fn names(asked: &[(&'static str, String)]) -> Vec<&'static str> {
    asked.iter().map(|(layout, _)| *layout).collect()
}

/// The layouts that mislead `seen`, by name alone.
fn misleading(piece: &str, read: &str, seen: impl Fn(&str) -> bool) -> Vec<String> {
    let wrong = misled_by_layouts(piece, read, &[], seen);
    wrong.iter().filter_map(|wrong| Some(wrong.split_once(": ")?.0.to_owned())).collect()
}

#[test]
fn asks_a_call_in_each_layout() {
    let asked = layouts(CALL, TOOL);
    let asked: Vec<(&str, &str)> = asked.iter().map(|(layout, text)| (*layout, text.as_str())).collect();
    assert_eq!(
        asked,
        [
            ("next line", "answersOf<T>(\n  \"vps-size\", \"m\")"),
            ("block comment", "answersOf<T>(/* why */ \"vps-size\", \"m\")"),
            ("line comment", "answersOf<T>(\n  // why, \"so\"\n  \"vps-size\", \"m\")"),
            ("by a name", "answersOf<T>(SAID, \"m\")"),
            ("backticks", "answersOf<T>(`vps-size`, \"m\")"),
            ("put together", "answersOf<T>(\"vps-siz\" + more, \"m\")"),
            ("type arguments", "answersOf<() => Size>(\"vps-size\", \"m\")"),
            ("no type arguments", "answersOf(\"vps-size\", \"m\")"),
        ]
    );
}

#[test]
fn asks_a_value_of_an_object_with_another_object_between_and_behind() {
    let (between, behind) = ("nested object between", "nested object behind");
    let asked = more(SERVER, NAME);
    assert_eq!(names(&asked), ["backticks", "put together", between, behind]);
    let nested = "server(zoe, { name: \"edge\", env: { X: \"1\" }, address: \"127.0.0.47\" })";
    assert_eq!(asked[2].1, nested);
    let last = "server(zoe, { name: \"edge\", address: \"127.0.0.47\", env: { X: \"1\" } })";
    assert_eq!(asked[3].1, last);
    // The last key has none behind it.
    assert_eq!(more(SERVER, "\"127.0.0.47\"")[2..], [(behind, last.to_owned())]);
    // A brace in a string or in another value closes nothing, and a comma at the end is not doubled.
    let asked = more("f({ a: KEY, b: \"\\\"}\", c: [{ d }],\n})", "KEY");
    assert_eq!(asked[1], (behind, "f({ a: KEY, b: \"\\\"}\", c: [{ d }], env: { X: \"1\" } })".to_owned()));
}

#[test]
fn asks_a_piece_only_what_it_can_stand_in() {
    let call = ["type arguments", "no type arguments"];
    for (piece, read, asked) in [
        ("import pad from \"left-pad\";", "\"left-pad\"", &["backticks", "put together"][..]),
        ("new URL(req.url, base)", "req.url", &call),
        ("ask<Map<string, () => Size>> (\n  SIZE)", "SIZE", &call),
        ("const say = () => (SIZE);", "SIZE", &[]),
        ("const size = big ? SIZE : 1;", "SIZE", &[]),
        ("const size = big ? 1 : SIZE;", "SIZE", &[]),
        ("f({ size: SIZE + 1, b })", "SIZE", &[]),
    ] {
        assert_eq!(names(&more(piece, read)), asked, "{piece}");
    }
    assert_eq!(more("ask<Map<string, () => Size>>(SIZE)", "SIZE")[1].1, "ask(SIZE)");
}

#[test]
fn says_the_layout_and_the_text_it_was_asked_with() {
    let wrong = misled_by_layouts(CALL, TOOL, &[], |text| !text.contains('`'));
    let said = "backticks: neither found nor said to be unread in \"answersOf<T>(`vps-size`, \\\"m\\\")\"";
    assert_eq!(wrong, [said]);
    assert!(misled_by_layouts(CALL, TOOL, &[("backticks", "a test")], |text| !text.contains('`')).is_empty());
}

#[test]
fn a_layout_to_pass_over_is_passed_over_for_a_reason_and_asked_of_the_piece() {
    let wrong = |layout, why| misled_by_layouts(CALL, TOOL, &[(layout, why)], |text| !text.contains("SAID"));
    assert_eq!(wrong("by a name", " "), ["by a name: say why the check passes it over"]);
    let seen = wrong("next line", "a test");
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(seen[0].starts_with("next line: said to be passed over, and the check sees it in "), "{seen:?}");
    assert!(seen[1].starts_with("by a name: neither found "), "{seen:?}");
    let not_asked = "nested object behind: said to be passed over, and not asked of this piece";
    assert!(wrong("nested object behind", "a test").iter().any(|wrong| wrong == not_asked));
}

#[test]
#[should_panic(expected = "the piece as it is, in no other layout: not seen in ")]
fn a_check_that_does_not_see_the_piece_as_it_is_fails_with_that() {
    in_every_layout(CALL, TOOL, &[("by a name", "a test")], |_| false);
}

#[test]
#[should_panic(expected = "has to stand in the piece once")]
fn a_text_that_is_not_in_the_piece_is_no_question() {
    in_every_layout(CALL, "\"vps\"", &[], |_| true);
}

/// Each was blocked for one of these in its review (#1864).
#[test]
fn finds_what_the_past_mistakes_passed_over() {
    let comments = ["block comment", "line comment"];
    let strings = ["by a name", "backticks", "put together"];
    let call = "answersOf<Answer>(\"vps-size\", \"m\")";
    let wrong = misleading(call, TOOL, |text| past::tools_asked(text).any(|tool| tool == "vps-size"));
    assert_eq!(wrong, [&comments[..], &strings, &["no type arguments"]].concat());

    let path = "\"/api/tools/vps-size\"";
    let wrong = misleading(&format!("fetch({path})"), path, |text| {
        let (paths, unread) = past::asked(&strip_all_ts_comments(text));
        paths.iter().any(|path| path == "tools/vps-size") || !unread.is_empty()
    });
    assert_eq!(wrong, ["by a name", "put together"]);

    let wrong = misleading(SERVER, NAME, |text| past::servers(text).contains("edge"));
    assert_eq!(wrong, [&comments[..], &strings, &["nested object between"]].concat());
}
