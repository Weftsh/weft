use super::*;

#[test]
fn char_literals_keep_a_single_closing_quote() {
    assert_eq!(strip_comments_preserving_newlines("'/'"), "'/'");
    assert_eq!(strip_comments_preserving_newlines("'\\''"), "'\\''");
    assert_eq!(strip_comments_preserving_newlines("'\\n'"), "'\\n'");
    assert_eq!(strip_comments_preserving_newlines("b'\\''"), "b'\\''");
    assert_eq!(strip_comments_preserving_newlines("'\\x7f'"), "'\\x7f'");
    assert_eq!(strip_comments_preserving_newlines("'\\u{1F600}'"), "'\\u{1F600}'");
}

#[test]
fn lifetimes_are_not_char_literals() {
    let code = "fn f<'a>(s: &'static str, t: &'_ str) { let _ = s; }";
    assert_eq!(strip_comments_preserving_newlines(code), code);
}

#[test]
fn lifetime_before_assert_does_not_join_unrelated_or_statement() {
    // Lifetimes and a real char lit must not suppress `;` splitting.
    let text = r#"
fn sample<'a>(s: &'static str) {
    let _ = '/';
    assert!(text.contains("(rate_limited)"));
    if a
        || other.contains("x")
    {
        let _ = 1;
    }
}
"#;
    let code = strip_comments_preserving_newlines(text);
    let stmts = split_rust_statements(&code);
    let joined = stmts.iter().map(|(_, s)| s.as_str()).collect::<Vec<_>>().join("\n---\n");
    // The assert statement must be alone — not fused with the later `||`.
    assert!(
        stmts.iter().any(|(_, s)| s.contains("contains(\"(rate_limited)\")") && !s.contains("||")),
        "assert fused with later ||:\n{joined}"
    );
    assert!(
        !stmts.iter().any(|(_, s)| {
            s.contains("contains(\"(rate_limited)\")") && s.contains("||") && s.contains("other.contains")
        }),
        "false-positive disjunction:\n{joined}"
    );
}

#[test]
fn nested_block_comments_are_stripped() {
    let text = "keep /* outer /* inner */ still comment */ here";
    assert_eq!(strip_comments_preserving_newlines(text), "keep  here");
}

#[test]
fn nested_block_comment_preserves_newlines_for_line_numbers() {
    let text = "a\n/*\n line2\n /* nest */\n line4\n*/\nb";
    let out = strip_comments_preserving_newlines(text);
    assert_eq!(out.matches('\n').count(), text.matches('\n').count());
    assert!(out.starts_with("a\n"));
    assert!(out.ends_with("\nb"));
}

#[test]
fn non_ascii_utf8_in_strings_and_comments_is_preserved_or_stripped_safely() {
    let text = "let s = \"café—done\"; // é comment\nlet t = \"ok\";";
    let out = strip_comments_preserving_newlines(text);
    assert!(out.contains("\"café—done\""), "{out}");
    assert!(!out.contains("é comment"), "{out}");
    assert!(out.contains("\"ok\""), "{out}");
}

#[test]
fn raw_strings_keep_comment_and_semicolon_lookalikes() {
    let text = r###"let s = r#"// not a comment ; ' either /* nor */"#; let t = 1;"###;
    let out = strip_comments_preserving_newlines(text);
    assert!(out.contains(r##"r#"// not a comment ; ' either /* nor */"#"##), "{out}");
    let stmts = split_rust_statements(&out);
    assert_eq!(stmts.len(), 2, "{stmts:?}");
}

#[test]
fn line_comment_does_not_eat_next_line() {
    let text = "a; // gone\nb;";
    assert_eq!(strip_comments_preserving_newlines(text), "a; \nb;");
}

#[test]
fn string_with_slash_star_does_not_start_a_block_comment() {
    let text = r#"let s = "/*"; let p = "/etc/ssh";"#;
    let out = strip_comments_preserving_newlines(text);
    assert!(out.contains("\"/*\""), "{out}");
    assert!(out.contains("\"/etc/ssh\""), "{out}");
}

#[test]
fn url_string_does_not_start_a_line_comment() {
    let text = r#"let u = "https://weft.sh"; let h = "x-forwarded-for";"#;
    let out = strip_comments_preserving_newlines(text);
    assert!(out.contains("\"x-forwarded-for\""), "{out}");
}

#[test]
fn blanks_what_is_in_literals_and_keeps_the_code_and_its_lines() {
    let text = "a(\"(b\nc\", r#\"d)\"#, ')', e::<'_>(f))";
    assert_eq!(blank_literals(text), "a(\n, , , e::<>(f))");
}

#[test]
fn gives_each_literal_as_it_is_written_and_where_it_starts() {
    let text = "a(\"(\\\"b\", r#\"d)\"#, ')', e::<'_>(f))";
    let literals = [(2, "\"(\\\"b\""), (10, "r#\"d)\"#"), (19, "')'"), (28, "'_")];
    assert_eq!(literals_of(text), literals);
}
