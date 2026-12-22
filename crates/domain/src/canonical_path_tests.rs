use proptest::prelude::*;

use super::*;

fn canonical(path: &str) -> String {
    CanonicalPath::of(path).as_str().to_owned()
}

#[test]
fn reads_every_spelling_of_a_path_as_the_one_a_browser_sends() {
    for (path, one) in [
        ("/admin", "/admin"),
        ("/%61dmin", "/admin"),
        ("//admin", "/admin"),
        ("/admin//x///y", "/admin/x/y"),
        ("/\\admin\\x", "/admin/x"),
        ("/./admin/.", "/admin/"),
        ("/x/../admin", "/admin"),
        ("/x/%2e%2E/admin", "/admin"),
        ("/x/.%2e/admin/..", "/"),
        ("/../../admin", "/admin"),
        ("/admin/", "/admin/"),
        ("/admin//", "/admin/"),
        ("", "/"),
        ("docs/x", "/docs/x"),
        ("/a b/\u{e9}", "/a%20b/%C3%A9"),
        ("/a%20b/%c3%a9", "/a%20b/%C3%A9"),
        ("/%5Bid%5D/%28x%29/a%2Bb%26c%40d", "/[id]/(x)/a+b&c@d"),
        ("/~x/!$'()*+,;=:@&|^", "/~x/!$'()*+,;=:@&|^"),
    ] {
        assert_eq!(canonical(path), one, "{path}");
    }
}

#[test]
fn a_slash_a_backslash_or_a_percent_sign_in_a_name_stays_in_it() {
    assert_eq!(canonical("/a%2fb/%5c/%2561"), "/a%2Fb/%5C/%2561");
    assert_eq!(CanonicalPath::of("/a%2fb").names(), None, "no file's name holds a slash");
    assert_eq!(CanonicalPath::of("/%5c").names(), None);
    assert_eq!(CanonicalPath::of("/a%00").names(), None);
    assert_eq!(CanonicalPath::of("/%ff").names(), None, "not UTF-8");
    assert_eq!(CanonicalPath::of("/a%20b/%2561/caf%C3%A9").names().unwrap(), ["a b", "%61", "caf\u{e9}"]);
    // A `%` that starts no byte is one: found by the fuzz targets, `%+2` is not two hexadecimal digits.
    for (path, name) in
        [("/%zz", "%zz"), ("/%+2", "%+2"), ("/%-1", "%-1"), ("/a%2", "a%2"), ("/%2%35", "%25")]
    {
        assert_eq!(CanonicalPath::of(path).names().unwrap(), [name], "{path}");
    }
}

#[test]
fn gives_back_what_the_visitor_wrote_for_a_part_of_the_path() {
    let path = CanonicalPath::of("//files/a%26b%2F%63//\u{e9}\\x");
    assert_eq!(path.as_str(), "/files/a&b%2Fc/%C3%A9/x");
    let written = |part: &str| {
        let at = path.as_str().find(part).unwrap();
        path.as_written(at..at + part.len())
    };
    assert_eq!(written("a&b"), "a%26b");
    assert_eq!(written("%2Fc"), "%2F%63");
    assert_eq!(written("c/%C3%A9"), "%63//\u{e9}");
    assert_eq!(written("%C3%A9/x"), "\u{e9}/x", "a backslash is never given back as one");
    assert_eq!(written("files"), "files");
    assert_eq!(path.as_written(0..path.as_str().len()), "//files/a%26b%2F%63//\u{e9}/x");
    assert_eq!(path.as_written(3..3), "");
    let cut = path.as_str().find("%C3").unwrap();
    assert_eq!(path.as_written(cut..cut + 2), "%C", "a part that cuts a character is the path's own text");
}

#[test]
fn a_pattern_reads_the_one_spelling_whatever_it_is_written_in() {
    for (src, one) in [
        ("^/admin(?:/(.*))?$", "^/admin(?:/(.*))?$"),
        ("^/%5Bid%5D/%28x%29$", "^/\\[id\\]/\\(x\\)$"),
        ("^/caf%c3%a9$", "^/caf%C3%A9$"),
        ("^/caf\u{e9}?$", "^/caf(?:%C3%A9)?$"),
        ("^/a b$", "^/a(?:%20)b$"),
        ("^/a%2fb/[^/%5B]+/\\%41$", "^/a%2Fb/[^/%5B]+/\\%41$"),
    ] {
        assert_eq!(pattern(src), one, "{src}");
    }
    assert_eq!(literal("/a b/%5Bid%5D/%2f"), "/a%20b/[id]/%2F");
}

/// `/100%` is the path `/100%25`, which a deploy's `^/100%$` stopped matching once every path had one spelling.
#[test]
fn a_percent_sign_that_starts_no_byte_is_matched_as_a_path_spells_one() {
    for (src, one) in [
        ("^/100%$", "^/100(?:%25)$"),
        (r"^/100\%/x$", "^/100(?:%25)/x$"),
        ("^/100%?/%2-%zz$", "^/100(?:%25)?/(?:%25)2-(?:%25)zz$"),
        (r"^/[^%]+%\.txt$", r"^/[^%]+(?:%25)\.txt$"),
        (r#"^/\{id\}"\#\?$"#, "^/(?:%7B)id(?:%7D)(?:%22)(?:%23)(?:%3F)$"),
    ] {
        assert_eq!(pattern(src), one, "{src}");
    }
    // The start of a byte still, where the expression goes on to match its digits.
    for src in ["^/(?:[^%]|%[0-9A-F]{2})+$", r"^/%\d\d$", "^/a%2[0-9A-F]$", "^/%(?:20|2B)$", r"^/\%2\w%..$"] {
        assert_eq!(pattern(src), src);
    }
}

#[test]
fn takes_the_steps_of_a_path_and_leaves_the_rest_as_it_was_written() {
    for (path, sent) in [
        ("/admin/../x", "/x"),
        ("/admin/%2E%2e/x", "/x"),
        ("/admin/..\\x", "/x"),
        ("/./files/a%2Fb//%63/", "/files/a%2Fb//%63/"),
        ("/a/b/..", "/a/"),
        ("/..", "/"),
    ] {
        assert_eq!(CanonicalPath::stepped(path).as_deref(), Some(sent), "{path}");
    }
    for path in ["/", "/files/a%2Fb/%63%26d", "/proxy/https://example.com//x", "/.well-known/x", "/a...b/..c"]
    {
        assert_eq!(CanonicalPath::stepped(path), None, "{path}");
    }
}

proptest! {
    /// What a deploy writes for one path, every character standing for itself, matches the path.
    #[test]
    fn an_expression_written_for_a_path_matches_it(path in "(/[%2e3Cza\u{e9} \"#`{}?+$.()-]{0,6}[a%]){1,3}") {
        let one = canonical(&path);
        let written = format!("^{}$", pattern(&fancy_regex::escape(&path)));
        let read = fancy_regex::Regex::new(&written).unwrap();
        prop_assert!(read.is_match(&one).unwrap(), "{} for {} on {}", written, path, one);
    }

    #[test]
    fn reading_a_path_again_changes_nothing(path in "(/|\\\\|%|2|e|E|5|c|f|\\.|a|\u{e9}| |\\?){0,16}") {
        let one = canonical(&path);
        prop_assert_eq!(&canonical(&one), &one, "{}", path);
        prop_assert!(one.starts_with('/') && !one.contains("//") && !one.contains('\\'), "{} is {}", path, one);
        prop_assert!(one.split('/').all(|name| name != "." && name != ".."), "{} is {}", path, one);
        prop_assert!(one.bytes().all(|b| b.is_ascii_graphic()), "{} is {}", path, one);
        let _ = CanonicalPath::of(&path).as_written(0..one.len());
        // What an app is sent reads as what the rules read, and steps nowhere from there.
        let sent = CanonicalPath::stepped(&path).unwrap_or_else(|| path.clone());
        prop_assert_eq!(&canonical(&sent), &one, "{} sent as {}", path, sent);
        prop_assert_eq!(CanonicalPath::stepped(&sent), None, "{} sent as {}", path, sent);
    }
}
