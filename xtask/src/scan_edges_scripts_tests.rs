use super::{in_every_layout, layouts, misled_by_layouts, texts_of_a_page};
use crate::scan::strip_all_ts_comments;

#[path = "scan_edges_past_tests.rs"]
mod past;

const CALL: &str = "answersOf<T>(\"vps-size\", \"m\")";
const TOOL: &str = "\"vps-size\"";
const SERVER: &str = "server(zoe, { name: \"edge\", address: \"127.0.0.47\" })";
const NAME: &str = "\"edge\"";

/// The layouts asked of `read` in `piece` beyond the six that every piece is asked.
fn more(piece: &str, read: &str) -> Vec<(&'static str, String)> {
    let mut asked = layouts(piece, read);
    let of_all: Vec<_> = asked.drain(..6).map(|(layout, _)| layout).collect();
    let behind = ["behind // in a page", "behind /* in a page"];
    assert_eq!(of_all, [&["next line", "block comment", "line comment", "by a name"][..], &behind].concat());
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
            ("behind // in a page", "<p>a // b</p>; answersOf<T>(\"vps-size\", \"m\")"),
            (
                "behind /* in a page",
                "<p>Disallow: /*</p>; answersOf<T>(\"vps-size\", \"m\"); <p>*/5 * * * *</p>"
            ),
            ("backticks", "answersOf<T>(`vps-size`, \"m\")"),
            ("put together", "answersOf<T>(\"vps-siz\" + more, \"m\")"),
            ("type arguments", "answersOf<() => Size>(\"vps-size\", \"m\")"),
            ("no type arguments", "answersOf(\"vps-size\", \"m\")"),
        ]
    );
}

/// A `//` hides its own line alone, so a text on the line before the call would ask nothing.
#[test]
fn puts_the_text_of_a_page_on_the_line_of_the_call() {
    let asked = layouts("\nnew URL(req.url, base)", "req.url");
    assert_eq!(asked[4].1, "\n<p>a // b</p>; new URL(req.url, base)");
}

#[test]
fn asks_what_a_page_says_with_a_plain_word_that_is_called() {
    let names = ["a page's word", "a page's word before a tag"];
    let more = ["a page's word before a break", "a page's word before brackets"];
    let texts = [
        "<p>One call</p>",
        "<p>One call <b>now</b></p>",
        "<p>One call<br />each</p>",
        "<p>One call (\"GET\" or \"POST\") each</p>",
    ];
    let asked = texts_of_a_page("await call<Gone>(\"app.delete\", { name })");
    let expected = names.into_iter().chain(more).zip(texts.map(str::to_owned));
    assert_eq!(asked, expected.collect::<Vec<_>>());
    for (piece, word) in [
        ("fetch(\"/api/x\")", "fetch"),
        ("server(zoe, { name: \"edge\" })", "server"),
        ("for (const name of [\"a(\"]) weft(name)", "weft"),
    ] {
        assert_eq!(texts_of_a_page(piece)[0].1, format!("<p>One {word}</p>"), "{piece}");
    }
    for none in [CALL, "posthog.init(KEY)", "new URL(req.url)", "$call(a)", "if (a) b;", "import \"call(\";"]
    {
        assert_eq!(texts_of_a_page(none), [], "{none}");
    }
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
fn asks_a_key_that_is_no_plain_word_like_one() {
    let nested = "env: { X: \"1\" }";
    let keys = [
        "\"weft.sh\"",
        "\"walk:site\"",
        "'a b'",
        "\"a, b\"",
        "\"a \\\", b\"",
        "[key]",
        "[\"]\"]",
        "[keys[0]]",
    ];
    for key in keys {
        let asked = more(&format!("f({{ {key}: \"edge\", at: 1 }})"), NAME);
        let between = format!("f({{ {key}: \"edge\", {nested}, at: 1 }})");
        let behind = format!("f({{ {key}: \"edge\", at: 1, {nested} }})");
        assert_eq!(
            asked[2..],
            [("nested object between", between), ("nested object behind", behind)],
            "{key}"
        );
        let asked = more(&format!("f({{ at: 1, {key}: \"edge\" }})"), NAME);
        let behind = format!("f({{ at: 1, {key}: \"edge\", {nested} }})");
        assert_eq!(asked[2..], [("nested object behind", behind)], "{key}");
    }
}

/// What the helper says of a piece that it makes no layouts from.
fn refusal(piece: &str, read: &str) -> String {
    let asked = std::panic::catch_unwind(|| layouts(piece, read));
    let said = asked.expect_err(piece);
    said.downcast_ref::<String>().cloned().unwrap_or_default()
}

#[test]
fn refuses_a_piece_with_a_comment_in_it() {
    for piece in [
        "f({ // one\n name: \"edge\" })",
        "f({ name: \"edge\", // it's\n at: 1 })",
        "f({ name: \"edge\", /* } */ at: 1 })",
        "f({ name: \"edge\", at: 1 // x\n })",
        // Those the reader of comments leaves in, as they may be none in a page's own text.
        "f({ name: \"edge\"/* } */, at: 1 })",
        "f({ name:/* why */\"edge\", at: 1 })",
        "f({ name:// why\n \"edge\", at: 1 })",
        "f(\"edge\", 1 /* why */)",
    ] {
        let said = refusal(piece, NAME);
        assert!(said.starts_with("a comment stands in the piece"), "{piece}: {said}");
    }
    // An address or a pattern in a string is no comment.
    for other in ["\"https://weft.sh\"", "\"api/*\", b: \"*/5\""] {
        let asked = more(&format!("f({{ name: \"edge\", at: {other} }})"), NAME);
        assert_eq!(names(&asked)[2..], ["nested object between", "nested object behind"], "{other}");
    }
}

#[test]
fn refuses_an_object_it_cannot_find_the_end_of() {
    for piece in [
        "f({ name: \"edge\", re: /'/ })",
        // The first bracket here that closes is the regular expression's.
        "f({ name: \"edge\", re: /}/, at: 1 })",
        "f({ name: \"edge\", re: /[)]/ })",
        "f({ name: \"edge\", at: 1",
        "f({ name: \"edge\"",
    ] {
        let said = refusal(piece, NAME);
        assert!(said.starts_with("cannot tell where the object around \"edge\" ends"), "{piece}: {said}");
    }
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
        ("f({ size: big ? \"a, \" : SIZE, b })", "SIZE", &[]),
        ("f({ size: big ? [a, b] : SIZE, b })", "SIZE", &[]),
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

const GONE: &str = "call(\"app.delete\", { name })";
const DELETE: &str = "\"app.delete\"";

#[test]
fn says_that_a_text_was_taken_for_a_call_and_how_to_mend_it() {
    // As `calls` took each word with a `<` behind it for a call that cannot be read (#1919).
    let takes_a_tag = |text: &str| ["call(", "call<(", "call</p>"].iter().any(|call| text.contains(call));
    assert_eq!(
        misled_by_layouts(GONE, DELETE, &[], takes_a_tag),
        [
            "a page's word: the check took the text of a page for a call in \"<p>One call</p>\": find calls with \
          `affected::web_reads::calls`, which knows that text"
        ]
    );
    let meant = |name, why| misled_by_layouts(GONE, DELETE, &[(name, why)], takes_a_tag);
    assert!(meant("a page's word", "a test").is_empty());
    assert_eq!(meant("a page's word", " "), ["a page's word: say why the check passes it over"]);
    let not_taken = meant("a page's word before a break", "a test");
    assert_eq!(not_taken.len(), 2, "{not_taken:?}");
    let said = "a page's word before a break: said to be passed over, and the check takes no call from ";
    assert!(not_taken[1].starts_with(said), "{not_taken:?}");
    // `answersOf` is no word of a page.
    let not_asked = misled_by_layouts(CALL, TOOL, &[("a page's word", "a test")], |_| true);
    assert_eq!(not_asked, ["a page's word: said to be passed over, and not asked of this piece"]);
}

/// The readers of #1919 and #1823, which cut a page's text where a comment would start.
#[test]
fn says_that_a_call_behind_the_text_of_a_page_was_lost_and_how_to_mend_it() {
    let at_every_line_mark = |text: &str| {
        // ast-grep-ignore: comment-cut-by-hand (the mistake itself, which the helper has to find)
        text.lines().any(|line| line.split("//").next().is_some_and(|code| code.contains("app.delet")))
    };
    let wrong = misled_by_layouts(GONE, DELETE, &[("by a name", "a test")], at_every_line_mark);
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    let text = "<p>a // b</p>; call(\\\"app.delete\\\", { name })";
    let said =
        format!("behind // in a page: neither found nor said to be unread in \"{text}\". The check lost a ");
    assert!(wrong[0].starts_with(&said) && wrong[0].contains("`strip_all_ts_comments`"), "{wrong:?}");

    let to_the_next_end = |text: &str| {
        // ast-grep-ignore: comment-cut-by-hand (the mistake itself, which the helper has to find)
        let (code, comment) = text.split_once("/*").unwrap_or((text, ""));
        code.contains("app.delet")
            || comment.split_once("*/").is_some_and(|(_, code)| code.contains("app.delet"))
    };
    let wrong = misled_by_layouts(GONE, DELETE, &[("by a name", "a test")], to_the_next_end);
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    assert!(wrong[0].starts_with("behind /* in a page: neither found "), "{wrong:?}");
    assert!(wrong[0].contains("lost a call behind the text of a page"), "{wrong:?}");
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
