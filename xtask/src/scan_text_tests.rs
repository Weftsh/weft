use super::*;

/// Both read a `//` alike: one of them once took a page's own for a comment, and `web_rules` missed what stood behind it.
const BOTH_OF_TYPESCRIPT: [fn(&str) -> String; 2] = [strip_ts_comments, strip_all_ts_comments];

#[test]
fn a_comment_goes_and_the_line_numbers_stay() {
    assert_eq!(strip_ts_comments("a(); // b()\n\n  // c()\nd();\n"), "a(); \n\n  \nd();\n");
    assert_eq!(
        strip_sql_comments("SELECT 1; -- 2\n/* a /* b */\n c */SELECT 3;"),
        "SELECT 1; \n \nSELECT 3;"
    );
    assert_eq!(strip_hash_comments("# a\nb: c # d\n  # e\nf: g\n"), "\nb: c \n  \nf: g\n");
    assert_eq!(strip_toml_comments("# a\n[b]# c\nd = 1 # e\n"), "\n[b]\nd = 1 \n");
}

#[test]
fn a_comment_mark_in_a_string_is_no_comment() {
    for kept in [
        r#"const a = "//cdn.weft.sh/x"; fetch(a);"#,
        r"const a = '/*'; fetch(a); const b = '*/';",
        "const a = `\n// ${b}\n`; fetch(a);",
        r#"const a = "\"//"; fetch(a);"#,
        r"const a = /^\/\//; fetch(a);",
    ] {
        assert_eq!(strip_ts_comments(kept), kept);
    }
    for kept in
        ["SELECT '--'; DROP TABLE a;", "SELECT 'it''s -- /*'; DROP TABLE a;", "ALTER TABLE \"a--b\" DROP c;"]
    {
        assert_eq!(strip_sql_comments(kept), kept);
    }
    for kept in ["run: echo '# a' && b", r#"a = "\" # b" "#, "run: echo a#b", "colour: '#fff'"] {
        assert_eq!(strip_hash_comments(kept), kept);
    }
    for kept in ["a = '# b'", r#"a = "\" # b""#, r##"a = { path = "../#1", b = "c" }"##] {
        assert_eq!(strip_toml_comments(kept), kept);
    }
}

#[test]
fn a_quote_in_a_comment_opens_no_string() {
    assert_eq!(strip_ts_comments("// don't\na(); // \"\nc(); // `\nd(); // e"), "\na(); \nc(); \nd(); ");
    assert_eq!(strip_sql_comments("-- don't\nSELECT 1; -- 2"), "\nSELECT 1; ");
    assert_eq!(strip_hash_comments("# don't\na: b # \"\nc: d # e"), "\na: b \nc: d ");
}

#[test]
fn an_apostrophe_in_prose_is_no_string_or_costs_its_line_alone() {
    assert_eq!(strip_hash_comments("name: don't # a\nb: c # d"), "name: don't \nb: c ");
    assert_eq!(strip_ts_comments("<p>Don't</p> // a\nb(); // c"), "<p>Don't</p> // a\nb(); ");
}

#[test]
fn an_address_in_a_pages_own_text_is_no_comment() {
    let kept = "<p>https://weft.sh</p>; fetch(a);";
    assert_eq!(strip_ts_comments(kept), kept);
}

/// Each has a `*/` further on, so a reader that took the first mark for a comment would lose the lines between.
#[test]
fn a_block_mark_that_opens_no_comment_hides_nothing_after_it() {
    for kept in [
        "<p>Put them in api/*</p>\n<button>go</button>\n<input />\n{/* the form */}\n",
        "<pre>\nDisallow: /*\n</pre>\n<button>go</button>\n{/* the form */}\n",
        "const g = /[/*]/;\nawait fetch(\"/x\");\n/** Says so. */\n",
    ] {
        assert_eq!(strip_ts_comments(kept), kept);
    }
}

#[test]
fn all_comments_go_but_a_block_mark_that_may_open_none() {
    for (text, code) in [
        ("/** it's a() // `b` */\nc();", " \nc();"),
        ("a(/* b\nc */ d); /**/ e();", "a( \n d);   e();"),
        ("// see /* a\nb(); /* c */", "\nb();  "),
        ("<pre>\nDisallow: /*\n</pre>\na();\n{/* b */}\n", "<pre>\nDisallow: /*\n</pre>\na();\n{ }\n"),
        ("const g = /[/*]/;\na();\n/** b */\n", "const g = /[/*]/;\na();\n \n"),
        ("<p>api/*</p>\na(\"*/5\");", "<p>api/*</p>\na(\"*/5\");"),
        ("a(\"/* b */\"); /* c", "a(\"/* b */\"); /* c"),
    ] {
        assert_eq!(strip_all_ts_comments(text), code);
    }
}

/// A `//` with a closing tag behind it on its line that nothing behind it opened stands in the text of a page.
#[test]
fn a_line_mark_in_the_text_of_a_page_hides_nothing_after_it() {
    for kept in ["<p>a // b</p>; go();", "<p>a // b <br /> <b>c</b></p>; go();", "<>a // b</>; go();"] {
        for strip in BOTH_OF_TYPESCRIPT {
            assert_eq!(strip(kept), kept);
        }
    }
    for (text, code) in [
        ("a(); // <p>b</p>\nc();", "a(); \nc();"),
        ("a(); // <Confirm />\n<p>b</p>", "a(); \n<p>b</p>"),
        ("// <>b</> of <C d={() => e()} />", ""),
    ] {
        for strip in BOTH_OF_TYPESCRIPT {
            assert_eq!(strip(text), code);
        }
    }
}

/// What stands behind the tag that closes the text is code: the `<Gone>` of a call there opens no tag of that text.
#[test]
fn a_line_mark_in_the_text_of_a_page_hides_no_call_with_type_arguments() {
    for kept in [
        "<p>a // b</p>; call<Gone>(\"app.delete\", { name })",
        "<p>a // b</p>; answersOf<T>(\"vps-size\", \"m\")",
        "<>a // b</>; call<Gone>(\"app.delete\")",
        "<p>a // b <br />c</p>; call<Gone>(\"app.delete\")",
    ] {
        for strip in BOTH_OF_TYPESCRIPT {
            assert_eq!(strip(kept), kept);
        }
    }
}

#[test]
fn a_comment_with_a_tag_right_behind_a_word_is_a_comment() {
    for comment in
        ["// see<br />", "// see<b>now</b>", "// see<b>now</b> and<br />", "// as call<Gone>() did"]
    {
        for strip in BOTH_OF_TYPESCRIPT {
            assert_eq!(strip(&format!("go(); {comment}\na();")), "go(); \na();", "{comment}");
        }
    }
}

/// Nothing of a page stands before a `//` that starts its line, so what stands behind it is not asked.
#[test]
fn a_line_mark_that_starts_its_line_opens_a_comment_whatever_stands_behind_it() {
    for (text, code) in [
        ("// data-agent-confirm={going} />\na();", "\na();"),
        ("a();\n  // <Confirm verb=\"x\" /></div>\nb();", "a();\n  \nb();"),
        ("<p>\r\n\t// b</p>\r\nc();", "<p>\r\n\t\nc();"),
        ("<p>\n  a // b</p>; go();", "<p>\n  a // b</p>; go();"),
        ("a(`\n`) // b</p>; go();", "a(`\n`) // b</p>; go();"),
    ] {
        for strip in BOTH_OF_TYPESCRIPT {
            assert_eq!(strip(text), code);
        }
    }
}

/// The `*/` further on is a page's own text too: one that closes a comment has a space, a closing mark or nothing after it.
#[test]
fn a_block_mark_closes_no_comment_before_a_word() {
    let kept = "<p>Disallow: /*</p>\n<script>fetch(\"/api/gone\")</script>\n<p>*/5 * * * *</p>";
    assert_eq!(strip_all_ts_comments(kept), kept);
    for end in ["\n", " ", ")", "}", "]", ",", ";", ""] {
        assert_eq!(strip_all_ts_comments(&format!("a(/* b */{end}")), format!("a( {end}"));
    }
}

#[test]
fn a_block_comment_nobody_closes_takes_nothing_with_it() {
    let kept = "SELECT 1; /* a\nDROP TABLE b;";
    assert_eq!(strip_sql_comments(kept), kept);
}

#[test]
fn text_that_is_not_ascii_or_ends_early_is_read_to_its_end() {
    assert_eq!(strip_ts_comments("é(\"é // ü\"); // é"), "é(\"é // ü\"); ");
    assert_eq!(strip_ts_comments("a\\"), "a\\");
    assert_eq!(strip_ts_comments("\"a\\"), "\"a\\");
    assert_eq!(strip_sql_comments("'a -- b"), "'a -- b");
    assert_eq!(strip_hash_comments(""), "");
}
