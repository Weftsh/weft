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
fn data_class_alone_does_not_satisfy_the_gate() {
    // Bypass: substring `class` inside `data-class` must not count as the class attribute.
    let text = "<button data-class=\"btn\">Run</button>\n";
    let bad = problems_in(text);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].1.contains("missing class"), "{bad:?}");
}

#[test]
fn opaque_class_expression_does_not_inherit_btn_from_another_attribute() {
    // `class={x}` has no quoted design-system token; `title="a btn here"` must not count.
    let text = "<button class={x} title=\"a btn here\">Run</button>\n";
    let bad = problems_in(text);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].1.contains("no .btn") || bad[0].1.contains("missing class"), "{bad:?}");
}

#[test]
fn class_after_aria_label_containing_class_word_passes() {
    let text = "<button aria-label=\"first class\" class=\"btn\">Go</button>\n";
    assert_eq!(problems_in(text), Vec::<(usize, &str)>::new());
}

#[test]
fn class_after_data_class_passes() {
    let text = "<button data-class=\"x\" class=\"btn\">Go</button>\n";
    assert_eq!(problems_in(text), Vec::<(usize, &str)>::new());
}

#[test]
fn class_list_directive_with_btn_passes() {
    let text = "<button class:list={[\"btn\"]}>Go</button>\n";
    assert_eq!(problems_in(text), Vec::<(usize, &str)>::new());
}

#[test]
fn class_ternary_expression_with_allowed_tokens_passes() {
    let text = "<button class={ok ? \"btn-primary\" : \"btn-secondary\"}>Go</button>\n";
    assert_eq!(problems_in(text), Vec::<(usize, &str)>::new());
}

#[test]
fn greater_than_inside_onclick_expression_does_not_end_the_tag() {
    let text = "<button onclick={() => go()} class=\"btn\">Go</button>\n";
    assert_eq!(problems_in(text), Vec::<(usize, &str)>::new());
}

#[test]
fn greater_than_inside_backtick_attribute_does_not_end_the_tag() {
    let text = "<button data-x={`a > b`} class=\"btn\">Go</button>\n";
    assert_eq!(problems_in(text), Vec::<(usize, &str)>::new());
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
    let text = "<!-- \" <button class=\"cta\"> -->\n<button type=\"button\">bare</button>\n";
    let bad = problems_in(text);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].1.contains("missing class"), "{bad:?}");
}

#[test]
fn escaped_quote_inside_class_does_not_end_the_attribute_early() {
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
