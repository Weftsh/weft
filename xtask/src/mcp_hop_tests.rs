use super::*;
use std::path::Path;

#[test]
fn this_tree_s_mcp_hop_forwards_client_headers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    assert_eq!(oneshot_forwards_client_headers(root), Vec::<String>::new());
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

#[test]
fn missing_forwarded_header_is_flagged() {
    let root = std::env::temp_dir().join(format!(
        "xtask-mcp-hop-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let path = root.join(MCP_HTTP);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        r#"
async fn perform_keyless() {
    for name in ["x-forwarded-for", "user-agent"] {
        let _ = name;
    }
    let _ = tools.oneshot(request).await;
}
"#,
    )
    .unwrap();
    let bad = oneshot_forwards_client_headers(&root);
    assert!(bad.iter().any(|p| p.contains("x-real-ip")), "{bad:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn header_names_only_in_a_comment_do_not_count() {
    let root = std::env::temp_dir().join(format!(
        "xtask-mcp-hop-comment-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let path = root.join(MCP_HTTP);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        r#"
// forward x-forwarded-for x-real-ip user-agent
async fn perform_keyless() {
    let _ = tools.oneshot(request).await;
}
"#,
    )
    .unwrap();
    let bad = oneshot_forwards_client_headers(&root);
    assert!(bad.len() >= 3, "{bad:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn url_string_with_slashes_does_not_strip_a_later_header_literal() {
    // `"https://…"` must not be treated as `//` or `/*` and erase `"x-forwarded-for"`.
    let root = std::env::temp_dir().join(format!(
        "xtask-mcp-hop-url-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let path = root.join(MCP_HTTP);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        r#"
async fn perform_keyless() {
    let _ = "https://weft.sh/*";
    for name in ["x-forwarded-for", "x-real-ip", "user-agent"] {
        let _ = name;
    }
    let _ = tools.oneshot(request).await;
}
"#,
    )
    .unwrap();
    assert_eq!(oneshot_forwards_client_headers(&root), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&root);
}
