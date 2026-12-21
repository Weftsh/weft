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

#[test]
fn checks_the_site_again_for_licence_copy_outside_rendered_guides() {
    for path in ["CONTRIBUTING.md", "CLAUDE.md", "ROADMAP.md", "web/dashboard/src/reveal.tsx"] {
        let plan = plan_for(&files(&[path]), &workspace());
        assert_eq!(
            plan.site,
            Some(Pages::Only(BTreeSet::new())),
            "{path}: licence copy the site gate reads; Lighthouse judges no page"
        );
    }
    let dashboard_src = plan_for(&files(&["web/dashboard/src/reveal.tsx"]), &workspace());
    assert!(
        dashboard_src.dashboard && dashboard_src.web_lint,
        "dashboard src still reaches the dashboard gate"
    );
}

/// Quoted strings inside `const NAME = [ ... ]` in TypeScript source.
fn ts_string_array(text: &str, name: &str) -> Vec<String> {
    let marker = format!("const {name} = [");
    let start = text.find(&marker).unwrap_or_else(|| panic!("missing `{marker}`"));
    let body = &text[start + marker.len()..];
    let end = body.find(']').unwrap_or_else(|| panic!("unclosed `{marker}`"));
    body[..end]
        .split(',')
        .filter_map(|part| {
            let part = part.trim().trim_matches('"');
            (!part.is_empty()).then(|| part.to_owned())
        })
        .collect()
}

/// A path the licence gate would scan under `dir`: `.md` where that tree is mostly prose, else `.ts`.
fn licence_sample(dir: &str) -> String {
    match dir {
        "docs" | "skills" => format!("{dir}/example.md"),
        _ => format!("{dir}/example.ts"),
    }
}

/// GitHub Actions `paths` filter: last matching pattern wins (`!` negates).
fn ci_paths_include(patterns: &[String], path: &str) -> bool {
    let mut matched = false;
    for pattern in patterns {
        if let Some(neg) = pattern.strip_prefix('!') {
            if ci_glob_match(neg, path) {
                matched = false;
            }
        } else if ci_glob_match(pattern, path) {
            matched = true;
        }
    }
    matched
}

fn ci_glob_match(pattern: &str, path: &str) -> bool {
    ci_glob_at(pattern.as_bytes(), path.as_bytes())
}

fn ci_glob_at(pattern: &[u8], path: &[u8]) -> bool {
    let mut pi = 0;
    let mut si = 0;
    while pi < pattern.len() {
        match pattern[pi] {
            b'*' if pattern.get(pi + 1) == Some(&b'*') => {
                pi += 2;
                if pattern.get(pi) == Some(&b'/') {
                    pi += 1;
                }
                if pi == pattern.len() {
                    return true;
                }
                while si <= path.len() {
                    if ci_glob_at(&pattern[pi..], &path[si..]) {
                        return true;
                    }
                    if si == path.len() {
                        break;
                    }
                    si += 1;
                }
                return false;
            }
            b'*' => {
                pi += 1;
                while si <= path.len() {
                    if path.get(si) == Some(&b'/') {
                        return ci_glob_at(&pattern[pi..], &path[si..]);
                    }
                    if ci_glob_at(&pattern[pi..], &path[si..]) {
                        return true;
                    }
                    if si == path.len() {
                        break;
                    }
                    si += 1;
                }
                return pi == pattern.len();
            }
            b'?' => {
                if si == path.len() || path[si] == b'/' {
                    return false;
                }
                pi += 1;
                si += 1;
            }
            c => {
                if path.get(si) != Some(&c) {
                    return false;
                }
                pi += 1;
                si += 1;
            }
        }
    }
    si == path.len()
}

/// `paths:` lists under both `push:` and `pull_request:` in `.github/workflows/ci.yml`.
fn ci_workflow_paths(text: &str) -> (Vec<String>, Vec<String>) {
    let mut push = Vec::new();
    let mut pull = Vec::new();
    let mut section = "";
    let mut in_paths = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("push:") {
            section = "push";
            in_paths = false;
            continue;
        }
        if trimmed.starts_with("pull_request:") {
            section = "pull";
            in_paths = false;
            continue;
        }
        if trimmed.starts_with("workflow_dispatch:") || trimmed.starts_with("concurrency:") {
            section = "";
            in_paths = false;
            continue;
        }
        if section.is_empty() {
            continue;
        }
        if trimmed == "paths:" {
            in_paths = true;
            continue;
        }
        if !in_paths {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- ") {
            let entry = rest.trim().trim_matches('"').to_owned();
            match section {
                "push" => push.push(entry),
                "pull" => pull.push(entry),
                _ => {}
            }
        } else if !trimmed.is_empty() && !trimmed.starts_with('#') {
            in_paths = false;
        }
    }
    (push, pull)
}

#[test]
fn every_licence_copy_path_triggers_the_site_gate_and_is_in_ci_paths() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let licence = std::fs::read_to_string(root.join("web/site/tests/steps/licence.ts"))
        .expect("read web/site/tests/steps/licence.ts");
    let copy_dirs = ts_string_array(&licence, "COPY_DIRS");
    let copy_files = ts_string_array(&licence, "COPY_FILES");
    assert!(
        copy_dirs.len() >= 4 && copy_files.len() >= 4,
        "expected COPY_DIRS and COPY_FILES from licence.ts, got dirs={copy_dirs:?} files={copy_files:?}"
    );

    let mut samples = copy_files.clone();
    samples.extend(copy_dirs.iter().map(|dir| licence_sample(dir)));
    for path in &samples {
        let plan = plan_for(&files(&[path.as_str()]), &workspace());
        assert!(
            plan.site.is_some(),
            "{path} is in licence.ts COPY_DIRS/COPY_FILES but does not trigger the site gate"
        );
    }

    for path in [
        "web/dashboard/src/example.ts",
        "CONTRIBUTING.md",
        "CLAUDE.md",
        "ROADMAP.md",
        "docs/e2e.md",
        "docs/decisions/example.md",
        "skills/weft/example.md",
    ] {
        let plan = plan_for(&files(&[path]), &workspace());
        assert_eq!(
            plan.site,
            Some(Pages::Only(BTreeSet::new())),
            "{path}: non-rendered licence copy must skip Lighthouse"
        );
    }

    let ci = std::fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("read ci.yml");
    let (push, pull) = ci_workflow_paths(&ci);
    assert_eq!(push, pull, "push.paths and pull_request.paths must stay identical");
    assert!(!push.is_empty(), "ci.yml paths lists were empty");
    for path in &samples {
        let md_under_dir =
            copy_dirs.iter().find_map(|dir| path.starts_with(dir).then(|| format!("{dir}/example.md")));
        assert!(
            ci_paths_include(&push, path),
            "{path} is licence copy but excluded by ci.yml paths {push:?}"
        );
        if let Some(md) = md_under_dir {
            // Prose trees (`docs/`, `skills/`) must keep `.md` re-included after `!**/*.md`.
            if md.starts_with("docs/") || md.starts_with("skills/") {
                assert!(
                    ci_paths_include(&push, &md),
                    "{md} under a licence COPY_DIRS entry is excluded by ci.yml paths {push:?}"
                );
            }
        }
    }
    for file in &copy_files {
        assert!(
            ci_paths_include(&push, file),
            "{file} is in COPY_FILES but excluded by ci.yml paths (often `!**/*.md` without a re-include)"
        );
    }
}
