use super::*;
use crate::scan::{Strings, at_the_edges};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xtask-hygiene-root-{label}-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn this_tree_s_hygiene_collector_is_rooted() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    assert_eq!(shape(root), Vec::<String>::new());
}

#[test]
fn missing_collect_from_is_flagged() {
    let root = temp_dir("missing");
    let path = root.join(COLLECT);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "pub fn collect() {}\n").unwrap();
    let bad = shape(&root);
    assert!(bad.iter().any(|p| p.contains("collect_from")), "{bad:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn commented_out_collect_from_does_not_satisfy_the_gate() {
    let root = temp_dir("commented-fn");
    let path = root.join(COLLECT);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "// fn collect_from(root: &Path) {}\npub fn collect() {}\n").unwrap();
    let bad = shape(&root);
    assert!(bad.iter().any(|p| p.contains("collect_from")), "{bad:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn absolute_etc_literal_is_flagged() {
    let root = temp_dir("etc");
    let path = root.join(COLLECT);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        "fn collect_from(root: &Path) {}\nfn bad() { let _ = \"/etc/ssh/sshd_config\"; }\n",
    )
    .unwrap();
    let bad = shape(&root);
    assert!(bad.iter().any(|p| p.contains("hardcoded")), "{bad:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn relative_join_and_comments_pass() {
    let root = temp_dir("ok");
    let path = root.join(COLLECT);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        r#"
//! Probes under root; production uses `/`.
fn collect_from(root: &Path, data_dir: &Path) {
    // never: "/etc/ssh/sshd_config"
    let _ = root.join("etc/ssh/sshd_config");
    let _ = Path::new("/"); // production root
    let _ = "https://example.com/etc/docs"; // URL, not a host path literal "/etc/"
}
"#,
    )
    .unwrap();
    assert_eq!(shape(&root), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn block_comment_with_unmatched_quote_and_etc_is_ignored() {
    let root = temp_dir("comment");
    let path = root.join(COLLECT);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        "fn collect_from(root: &Path) {}\n/* \" /etc/ssh/sshd_config */\nlet _ = root.join(\"etc/ssh\");\n",
    )
    .unwrap();
    assert_eq!(shape(&root), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn slash_slash_inside_block_comment_does_not_hide_a_real_etc_literal() {
    // `line_code` before block-strip would truncate at `//` inside `/* … */` and miss the path.
    let root = temp_dir("nested-slash");
    let path = root.join(COLLECT);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        "fn collect_from(root: &Path) {}\n/* // note */ let p = \"/etc/ssh/sshd_config\";\n",
    )
    .unwrap();
    let bad = shape(&root);
    assert!(bad.iter().any(|p| p.contains("hardcoded")), "{bad:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn multi_line_block_comment_with_etc_is_ignored() {
    let root = temp_dir("multi-block");
    let path = root.join(COLLECT);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        "fn collect_from(root: &Path) {}\n/*\n \"/etc/ssh/sshd_config\"\n */\nlet _ = root.join(\"etc/ssh\");\n",
    )
    .unwrap();
    assert_eq!(shape(&root), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn string_containing_block_comment_opener_does_not_swallow_a_later_etc_literal() {
    let root = temp_dir("string-opener");
    let path = root.join(COLLECT);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        "fn collect_from(root: &Path) {}\nlet s = \"/*\"; let p = \"/etc/ssh/sshd_config\";\n",
    )
    .unwrap();
    let bad = shape(&root);
    assert!(bad.iter().any(|p| p.contains("hardcoded")), "{bad:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn is_asked_the_hard_cases() {
    let root = temp_dir("edges");
    let path = root.join(COLLECT);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let strings = Strings::Read("the path it looks for is in one");
    at_the_edges("const P: &str = \"/etc/ssh/sshd_config\";", strings, |text| {
        std::fs::write(&path, text).unwrap();
        shape(&root).iter().any(|problem| problem.contains("hardcoded"))
    });
    let _ = std::fs::remove_dir_all(&root);
}
