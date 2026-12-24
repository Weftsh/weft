use super::*;
use crate::scan::{Strings, at_the_edges};
use std::path::Path;

#[test]
fn this_tree_s_mcp_hop_hands_on_the_visitor() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    assert_eq!(oneshot_hands_on_the_visitor(root), Vec::<String>::new());
}

#[test]
fn this_tree_s_http_tests_avoid_disjunctive_error_contains() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let files = crate::scan::repo_files(root).expect("ls-files");
    let found = shape(root, &files);
    assert!(
        found.iter().all(|p| !p.contains("disjunctive")),
        "unexpected disjunctive error asserts: {found:?}"
    );
}

#[test]
fn single_error_code_contains_passes() {
    let text = r#"
    assert!(text.contains("(rate_limited)"), "expected (rate_limited), got: {text}");
    assert!(!text.contains("(internal)"), "must not fall back to (internal): {text}");
"#;
    assert_eq!(disjunctive_error_contains("t.rs", text), Vec::<String>::new());
}

#[test]
fn disjunctive_error_contains_on_one_line_is_rejected() {
    let text = r#"
    assert!(text.contains("(rate_limited)") || text.contains("(internal)"), "{text}");
"#;
    let bad = disjunctive_error_contains("mcp_http_tests.rs", text);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].contains("PR #78"), "{bad:?}");
}

#[test]
fn rustfmt_wrapped_disjunctive_contains_is_rejected() {
    let text = r#"
    assert!(
        text.contains("(rate_limited)")
            || text.contains("too many"),
        "{text}"
    );
"#;
    let bad = disjunctive_error_contains("mcp_http_tests.rs", text);
    assert!(!bad.is_empty(), "{bad:?}");
    assert!(bad.iter().any(|p| p.contains("PR #78")), "{bad:?}");
}

#[test]
fn wrapped_reverse_order_disjunctive_contains_is_rejected() {
    // Line 1 has no error-code needle; line 2 starts with `||` and the error code.
    let text = r#"
    assert!(
        text.contains("too many")
            || text.contains("(rate_limited)"),
        "{text}"
    );
"#;
    let bad = disjunctive_error_contains("mcp_http_tests.rs", text);
    assert!(!bad.is_empty(), "{bad:?}");
    assert!(bad.iter().any(|p| p.contains("PR #78")), "{bad:?}");
}

#[test]
fn trailing_or_wrap_disjunctive_contains_is_rejected() {
    // `||` at end of line 1; second contains on the next line without a leading `||`.
    let text = r#"
    assert!(
        text.contains("(rate_limited)") ||
            text.contains("(internal)"),
        "{text}"
    );
"#;
    let bad = disjunctive_error_contains("mcp_http_tests.rs", text);
    assert!(!bad.is_empty(), "{bad:?}");
    assert!(bad.iter().any(|p| p.contains("PR #78")), "{bad:?}");
}

#[test]
fn semicolon_bounds_statements_so_adjacent_or_is_not_a_false_positive() {
    let text = r#"
    assert!(text.contains("(rate_limited)"));
    if a
        || b.contains("x")
    {
        let _ = 1;
    }
"#;
    assert_eq!(disjunctive_error_contains("mcp_http_tests.rs", text), Vec::<String>::new());
}

#[test]
fn lifetimes_and_char_lits_do_not_fuse_assert_with_later_or() {
    // Regression: treating `'a` / `'static` / `'/'` as quotes suppressed `;` splitting.
    let text = r#"
fn check<'a>(s: &'static str) {
    let _ = '/';
    assert!(text.contains("(rate_limited)"));
    if ready
        || other.contains("x")
    {
        let _ = s;
    }
}
"#;
    assert_eq!(disjunctive_error_contains("mcp_http_tests.rs", text), Vec::<String>::new());
}

#[test]
fn unrelated_disjunctive_contains_is_allowed() {
    let text = r#"
    assert!(err.contains("boom") || err.contains("startup"), "{err}");
"#;
    assert_eq!(disjunctive_error_contains("other_tests.rs", text), Vec::<String>::new());
}

#[test]
fn commented_out_violation_is_ignored() {
    let text = r#"
    // assert!(text.contains("(rate_limited)") || text.contains("(internal)"));
    assert!(text.contains("(rate_limited)"), "ok");
"#;
    assert_eq!(disjunctive_error_contains("mcp_http_tests.rs", text), Vec::<String>::new());
}

/// The hop as it stands, in short.
const HOP: &str = r#"
async fn perform_keyless(tools: Router, visitor: Visitor, headers: &HeaderMap) {
    let _ = "https://weft.sh/*";
    let request = Request::builder().uri(path).extension(visitor);
    let request = request.header(header::USER_AGENT, headers.get(header::USER_AGENT));
    let _ = tools.oneshot(request).await;
}
"#;

#[test]
fn a_hop_that_does_not_say_whose_call_it_is_is_flagged() {
    // `"https://…"` must not be treated as `//` or `/*` and erase what comes after it.
    assert_eq!(hop(HOP), Vec::<String>::new());
    for (gone, says) in [
        (".extension(visitor)", "hand on whose call it is"),
        ("header::USER_AGENT", "`user-agent`"),
        ("tools.oneshot(request).await", "missing Router::oneshot"),
    ] {
        let bad = hop(&HOP.replace(gone, "x"));
        assert!(bad.len() == 1 && bad[0].contains(says), "{gone}: {bad:?}");
        let said = hop(&format!("// it's {gone} \"\n/* {gone} */{}", HOP.replace(gone, "x")));
        assert_eq!(said, bad, "said in a comment alone");
    }
}

/// As the hop was: it copied the headers a caller sent, and the tool kept its rate by the first address in them.
#[test]
fn a_hop_that_takes_a_callers_word_for_whose_call_it_is_is_flagged() {
    for header in ["\"x-forwarded-for\"", "\"x-real-ip\"", "header::FORWARDED", "\"forwarded\""] {
        let bad =
            hop(&HOP.replace("let _ = \"https", &format!("let _ = headers.get({header}); let _ = \"https")));
        assert!(bad.len() == 1 && bad[0].contains("anyone may send it"), "{header}: {bad:?}");
    }
    assert_eq!(hop(&format!("// never x-forwarded-for, \"x-real-ip\"\n{HOP}")), Vec::<String>::new());
}

#[test]
fn is_asked_the_hard_cases() {
    let either = r#"assert!(text.contains("(rate_limited)") || text.contains("(internal)"), "{text}");"#;
    at_the_edges(either, Strings::Skipped, |text| !disjunctive_error_contains("t.rs", text).is_empty());
    let strings = Strings::Read("a header's name is in one");
    at_the_edges("let _ = headers.get(\"x-real-ip\");", strings, |text| {
        hop(text).iter().any(|problem| problem.contains("anyone may send it"))
    });
}
