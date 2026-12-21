use std::path::Path;

use super::*;

/// Parses every source file path mapped by `GUIDES` and `SERVED` in `web/site/src/docs-links.mjs`,
/// resolved relative to the repository root (since `docs-links.mjs` writes paths relative to `docs/`).
fn docs_links_sources(text: &str) -> Vec<String> {
    let mut sources = Vec::new();
    for marker in ["export const GUIDES = {", "const SERVED = {"] {
        let Some(start) = text.find(marker) else { continue };
        let body = &text[start + marker.len()..];
        let Some(end) = body.find("};") else { continue };
        for line in body[..end].lines().chain(std::iter::once(&body[..end])) {
            let _ = line;
        }
        // Extract each `"key": "value"` pair inside the object literal.
        let block = &body[..end];
        let mut rest = block;
        while let Some(colon) = rest.find(':') {
            let left = rest[..colon].trim();
            if let Some(key) = left
                .rsplit(',')
                .next()
                .map(str::trim)
                .and_then(|s| s.strip_prefix('"'))
                .and_then(|s| s.strip_suffix('"'))
            {
                let resolved = if let Some(rel) = key.strip_prefix("../") {
                    rel.to_owned()
                } else {
                    format!("docs/{key}")
                };
                if !sources.contains(&resolved) {
                    sources.push(resolved);
                }
            }
            rest = &rest[colon + 1..];
        }
    }
    sources
}

#[test]
fn every_source_file_mapped_by_docs_links_triggers_the_site_gate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let text = std::fs::read_to_string(root.join("web/site/src/docs-links.mjs"))
        .expect("read web/site/src/docs-links.mjs");
    let sources = docs_links_sources(&text);
    assert!(sources.len() >= 5, "expected GUIDES and SERVED entries from docs-links.mjs, got {sources:?}");
    assert!(sources.contains(&"README.md".to_owned()), "missing README.md in {sources:?}");
    for source in &sources {
        let plan = plan_for(&files(&[source.as_str()]), &workspace());
        assert!(
            plan.site.is_some(),
            "{source} is mapped by web/site/src/docs-links.mjs but does not trigger the site gate"
        );
    }
}

#[test]
fn checks_the_site_again_when_a_guide_it_renders_changes_and_lighthouse_skips_other_docs() {
    for (guide, page) in [("docs/guide.md", "/docs/guide"), ("docs/self-hosting.md", "/docs/self-hosting")] {
        let plan = plan_for(&files(&[guide]), &workspace());
        assert_eq!(
            plan.site,
            Some(Pages::Only(BTreeSet::from([page]))),
            "weft.sh renders {guide} at {page} alone"
        );
        assert_eq!(plan.rust, crates(&[]), "{guide} is read by no crate");
    }
    let plan = plan_for(&files(&["docs/e2e.md", "docs/decisions/0104-docs-on-weft-sh.md"]), &workspace());
    assert_eq!(
        plan.site,
        Some(Pages::Only(BTreeSet::new())),
        "other docs still run the site gate (licence copy) but move no Lighthouse page"
    );
}

#[test]
fn a_change_to_docs_decisions_triggers_the_site_gate() {
    let plan = plan_for(&files(&["docs/decisions/0213-mcp-weft-sh-keyless-and-directory.md"]), &workspace());
    assert!(
        plan.site.is_some(),
        "docs/decisions is copy the site's licence gate reads; skipping site lets OSI wording land"
    );
    assert_eq!(plan.site, Some(Pages::Only(BTreeSet::new())), "a decision alone moves no Lighthouse page");
    assert_eq!(plan.rust, crates(&[]));
    assert!(!plan.dashboard && !plan.app_sdk && !plan.web_lint);
}
