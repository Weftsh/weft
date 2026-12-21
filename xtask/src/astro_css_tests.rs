use super::check_source;

fn tokens(problems: &[String]) -> Vec<&str> {
    problems.iter().filter_map(|p| p.split('`').nth(1)).collect()
}

#[test]
fn refuses_pre_pr59_calculator_line_item_selectors() {
    let source = r#"---
const x = 1;
---
<section class="side">
  <ul id="vercel-lines"></ul>
  <span>Team seats</span>
</section>
<style>
  .side li { display: flex; }
  .side li span:last-child { white-space: nowrap; }
</style>
"#;
    let found = check_source("calc.astro", source);
    let got = tokens(&found);
    assert!(got.contains(&"li"), "{found:?}");
    assert!(found.iter().any(|f| f.contains(":global")), "{found:?}");
    // `span` is in the static template (form labels); only the JS-built `li` is missing.
    assert!(!got.contains(&"span"), "{found:?}");
}

#[test]
fn accepts_calculator_fix_with_global_wrappers() {
    let source = r#"---
---
<section class="side">
  <ul id="vercel-lines"></ul>
  <span>label</span>
</section>
<style>
  .side :global(li) { display: flex; }
  .side :global(li span:last-child) { white-space: nowrap; }
</style>
"#;
    assert_eq!(check_source("calc.astro", source), Vec::<String>::new());
}

#[test]
fn refuses_pre_fix_json_check_dynamic_note_classes() {
    let source = r#"---
---
<div class="vj-columns">
  <ul id="vj-supported"></ul>
</div>
<style>
  .vj-note { color: red; }
  .vj-columns li.empty { font-style: italic; }
</style>
"#;
    let found = check_source("vj.astro", source);
    let got = tokens(&found);
    assert!(got.contains(&".vj-note"), "{found:?}");
    assert!(got.contains(&"li") || got.contains(&".empty"), "{found:?}");
}

#[test]
fn accepts_json_check_fix_with_global_note_classes() {
    let source = r#"---
---
<div class="vj-columns">
  <ul id="vj-supported"></ul>
</div>
<style>
  :global(.vj-note) { color: red; }
  .vj-columns :global(li.empty) { font-style: italic; }
</style>
"#;
    assert_eq!(check_source("vj.astro", source), Vec::<String>::new());
}

#[test]
fn ignores_style_is_global() {
    let source = r#"---
---
<div class="wrap"></div>
<style is:global>
  .missing { color: red; }
  orphan { display: block; }
</style>
"#;
    assert_eq!(check_source("g.astro", source), Vec::<String>::new());
}

#[test]
fn media_keyframes_comments_pseudos_and_class_list_do_not_false_positive() {
    let source = r#"---
---
<div class:list={["row", cond && "active"]}>
  <button type="button" class="cta">Go</button>
</div>
<style>
  /* .ghost should not be read from this comment */
  .row:hover .cta:not(.ghost) { color: blue; }
  .row:where(.active) { outline: 1px solid; }
  .row:is(.active, .cta) { opacity: 1; }
  @media (max-width: 720px) {
    .row { gap: 8px; }
  }
  @keyframes pulse {
    from { opacity: 0; }
    50% { opacity: 1; }
    to { opacity: 0; }
  }
  @font-face {
    font-family: "Demo";
    src: local("Demo");
  }
</style>
"#;
    assert_eq!(check_source("ok.astro", source), Vec::<String>::new());
}

#[test]
fn extracts_classes_from_dynamic_class_expressions() {
    let source = r#"---
---
<article class={featured ? "plan featured" : "plan"}>
  <p class={pending ? "price pending" : "price"}></p>
</article>
<style>
  .plan.featured { border: 1px solid; }
  .price.pending { color: gray; }
</style>
"#;
    assert_eq!(check_source("dyn.astro", source), Vec::<String>::new());
}

#[test]
fn allows_html_body_star_and_root_without_template_nodes() {
    let source = r#"---
---
<div class="page"></div>
<style>
  :root { --x: 1; }
  html, body { margin: 0; }
  * { box-sizing: border-box; }
  .page { padding: 1rem; }
</style>
"#;
    assert_eq!(check_source("doc.astro", source), Vec::<String>::new());
}
