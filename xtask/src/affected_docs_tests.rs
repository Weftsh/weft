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
        plan.site, None,
        "no page of the site is made from these, and the static checks read their words"
    );
}

/// PR #78 said in a decision what the site must not, in a change that ran no check of it (decision 0213's first words).
/// Every run starts with the static checks, so a decision's words are read whether or not the site is built.
#[test]
fn the_static_checks_read_the_words_of_every_doc_and_ci_runs_for_each() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for doc in [
        "docs/decisions/0213-mcp-weft-sh-keyless-and-directory.md",
        "docs/mcp-directory-submissions.md",
        "docs/e2e.md",
    ] {
        assert!(root.join(doc).exists(), "{doc}");
        assert!(crate::licence_words::read(doc), "{doc} is copy the licence check must read");
        let plan = plan_for(&files(&[doc]), &workspace());
        assert_eq!((plan.site, plan.rust), (None, crates(&[])), "{doc} needs neither a browser nor a build");
    }
    let ci = std::fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("read ci.yml");
    assert_eq!(
        ci.matches("- \"docs/**\"").count(),
        2,
        "a push and a pull request that touch only docs start CI"
    );
    assert!(!ci.contains("!docs/"), "no doc is left out of what starts CI");
}
