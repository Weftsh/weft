use super::*;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xtask-site-buttons-{label}-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn design_system_buttons_pass() {
    let text = r#"
---
const label = "Go";
---
<button type="submit" class="cta" id="run">{label}</button>
<button type="button" class="button-quiet" data-copy="x">Copy</button>
<a class="btn btn-primary" href="/">Deploy</a>
"#;
    assert_eq!(problems_in(text), Vec::<(usize, &str)>::new());
}

#[test]
fn bare_button_without_class_is_rejected() {
    let text = "<button type=\"submit\">Run</button>\n";
    let bad = problems_in(text);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert_eq!(bad[0].0, 1);
    assert!(bad[0].1.contains("missing class"), "{bad:?}");
}

#[test]
fn button_with_unrelated_class_is_rejected() {
    let text = "<button class=\"primary large\">Go</button>\n";
    let bad = problems_in(text);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].1.contains("no .btn"), "{bad:?}");
}

#[test]
fn html_comment_and_frontmatter_are_skipped() {
    let text = r#"
---
// fake <button> in frontmatter
---
<!-- <button type="submit">commented</button> -->
<button class="btn btn-secondary">Ok</button>
"#;
    assert_eq!(problems_in(text), Vec::<(usize, &str)>::new());
}

#[test]
fn multi_line_button_tag_is_read_through_quotes() {
    let text = "<button\n  type=\"submit\"\n  class=\"cta\"\n  id=\"x\"\n>Go</button>\n";
    assert_eq!(problems_in(text), Vec::<(usize, &str)>::new());
}

#[test]
fn unmatched_quote_inside_html_comment_does_not_hide_a_real_button() {
    // Adversarial parser boundary: a `"` inside a comment must not leave the scanner in a string.
    let text = "<!-- \" <button class=\"cta\"> -->\n<button type=\"button\">bare</button>\n";
    let bad = problems_in(text);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].1.contains("missing class"), "{bad:?}");
}

#[test]
fn escaped_quote_inside_class_does_not_end_the_attribute_early() {
    // class="btn \"odd\"" still contains the btn token.
    let text = "<button class=\"btn \\\"odd\\\"\">Go</button>\n";
    assert_eq!(problems_in(text), Vec::<(usize, &str)>::new());
}

#[test]
fn shape_flags_a_bare_button_in_web_site() {
    let root = temp_dir("flag");
    let file = "web/site/src/pages/tools/bad.astro";
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "<button type=\"submit\">Run</button>\n").unwrap();
    let found = shape(&root, &[file.to_owned()]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("WEF-84"), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn this_tree_s_site_buttons_are_clean() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let files = crate::scan::repo_files(root).expect("ls-files");
    assert_eq!(shape(root, &files), Vec::<String>::new());
}
