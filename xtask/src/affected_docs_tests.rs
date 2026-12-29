use super::*;
use crate::own_tree::{file, whole};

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
    let text = std::fs::read_to_string(file("web/site/src/docs-links.mjs"))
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
    for (guide, page) in [
        ("docs/quick-start.md", "/docs/quick-start"),
        ("docs/guide.md", "/docs/guide"),
        ("docs/self-hosting.md", "/docs/self-hosting"),
    ] {
        let plan = plan_for(&files(&[guide]), &workspace());
        assert_eq!(
            plan.site,
            Some(Pages::Only(BTreeSet::from([page]))),
            "weft.sh renders {guide} at {page} alone"
        );
        assert_eq!(plan.rust, crates(&["weft-cli"]), "the CLI's tests alone read {guide}'s commands");
    }
    let plan = plan_for(&files(&["docs/e2e.md", "docs/decisions/0104-docs-on-weft-sh.md"]), &workspace());
    assert_eq!(
        plan.site, None,
        "no page of the site is made from these, and the static checks read their words"
    );
}

#[test]
fn runs_the_clis_tests_for_every_file_whose_commands_they_read() {
    // The last is one nobody has named: a new guide is read from its first day.
    for read in ["README.md", "web/app-sdk/README.md", "docs/guide.md", "docs/threat-model.md", "docs/new.md"]
    {
        let plan = plan_for(&files(&[read]), &workspace());
        assert!(plan.rust.has("weft-cli"), "{read}: {:?}", plan.rust);
        assert!(!plan.rust.has("weft-control-plane"), "nothing that depends on it: {:?}", plan.rust);
    }
    for unread in [
        "docs/decisions/0104-docs-on-weft-sh.md",
        "docs/e2e/47-a-custom-domains-dns-record.md",
        "docs/working/testing.md",
        "docs/screen.png",
    ] {
        assert_eq!(plan_for(&files(&[unread]), &workspace()).rust, crates(&[]), "{unread}");
    }
}

/// PR #78 said in a decision what the site must not, in a change that ran no check of it (decision 0213's first words).
/// Every run starts with the static checks, so a decision's words are read whether or not the site is built.
#[test]
fn the_static_checks_read_the_words_of_every_doc_and_ci_runs_for_each() {
    for doc in [
        "docs/decisions/0213-mcp-weft-sh-keyless-and-directory.md",
        "docs/mcp-directory-submissions.md",
        "docs/e2e.md",
        "docs/e2e/47-a-custom-domains-dns-record.md",
    ] {
        // `whole()`, as this holds that a change to it runs no crate's tests, this one among them.
        assert!(whole().join(doc).exists(), "{doc}");
        assert!(crate::licence_words::read(doc), "{doc} is copy the licence check must read");
        let plan = plan_for(&files(&[doc]), &workspace());
        // The CLI's tests read a guide's commands, as the test above says.
        let tested = if is_a_guide(doc) { crates(&["weft-cli"]) } else { crates(&[]) };
        assert_eq!(
            (plan.site, plan.rust),
            (None, tested),
            "{doc} needs no browser, and no build but a guide's"
        );
    }
    let ci = std::fs::read_to_string(file(".github/workflows/ci.yml")).expect("read ci.yml");
    assert_eq!(ci.matches("- \"docs/**\"").count(), 1, "a push that touches only docs starts CI");
    assert!(!ci.contains("!docs/"), "no doc is left out of what starts CI");
    assert_eq!(pull_request_filters(&ci), Some(Vec::new()), "and every pull request does");
}

/// Each model's words were in `specs/README.md` until #791, and a change to them alone started no gate.
#[test]
fn what_is_said_of_a_model_starts_neither_tlc_nor_a_crates_tests() {
    let words = "specs/tla/CloudLimit.md";
    assert_eq!(
        plan_for(&files(&[words]), &workspace()),
        plan_for(&files(&["specs/README.md"]), &workspace())
    );
    let code = "bins/router/src/serve.rs";
    assert_eq!(plan_for(&files(&[code, words]), &workspace()), plan_for(&files(&[code]), &workspace()));
}

/// #336 and #370 left decision 0042 saying something else than the contract, and no test read it.
#[test]
fn tests_the_contract_when_the_decision_it_is_held_to_changes_alone() {
    let plan = plan_for(&files(&["docs/decisions/0042-the-dashboard.md"]), &workspace());
    assert_eq!((plan.site, plan.rust), (None, crates(&["weft-contracts"])));
}

#[test]
fn copy_that_is_no_page_of_the_site_is_read_by_the_static_checks_and_starts_no_browser() {
    for path in ["CONTRIBUTING.md", "CLAUDE.md", "ROADMAP.md"] {
        assert!(crate::licence_words::read(path), "{path}");
        assert_eq!(plan_for(&files(&[path]), &workspace()).site, None, "{path} is no page of weft.sh");
    }
    let dashboard_src = plan_for(&files(&["web/dashboard/src/reveal.tsx"]), &workspace());
    assert!(crate::licence_words::read("web/dashboard/src/reveal.tsx"));
    assert!(
        dashboard_src.dashboard && dashboard_src.web_lint && dashboard_src.site.is_none(),
        "the dashboard's own gates run for its code, and the site's do not"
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

/// A `.md` path under `dir`: `licence.ts` scans Markdown in every `COPY_DIRS` entry (`COPY_EXT`).
fn licence_sample(dir: &str) -> String {
    format!("{dir}/example.md")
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

/// What `on` says of `event` in a workflow, its comments left out and up to the next event. `None` where the event has
/// no line of its own, as in `on: [push, pull_request]` or `pull_request: { paths: [docs/**] }`.
fn event_lines(text: &str, event: &str) -> Option<Vec<String>> {
    let text = crate::scan::strip_hash_comments(text);
    let (_, on) = text.split_once("\non:\n")?;
    let lines = on.lines().map(str::trim_end).filter(|line| !line.is_empty());
    let mut lines = lines.take_while(|line| line.starts_with(' '));
    lines.find(|line| *line == format!("  {event}:"))?;
    Some(lines.take_while(|line| line.starts_with("   ")).map(|line| line.trim().to_owned()).collect())
}

/// What keeps some pull requests from starting a workflow: anything said under `pull_request:` does.
fn pull_request_filters(text: &str) -> Option<Vec<String>> {
    event_lines(text, "pull_request")
}

/// The `paths:` of the pushes that start ci.yml.
fn ci_push_paths(text: &str) -> Vec<String> {
    let push = event_lines(text, "push").expect("ci.yml starts on a push");
    let paths = push.iter().skip_while(|line| *line != "paths:").skip(1);
    paths.map_while(|line| line.strip_prefix("- ")).map(|path| path.trim_matches('"').to_owned()).collect()
}

/// `main` asks every pull request for `gates`, a job of ci.yml. While `pull_request:` had `paths`, one that changed only
/// `specs/tla/StepTold.md` never got that check, and waited for ever with nothing red (#1617).
#[test]
fn every_pull_request_starts_the_workflow_of_the_check_that_main_asks_for() {
    let ci = std::fs::read_to_string(file(".github/workflows/ci.yml")).expect("read ci.yml");
    assert!(ci.contains("\n  gates:\n"), "the check `gates` is a job of ci.yml");
    assert_eq!(
        pull_request_filters(&ci),
        Some(Vec::new()),
        "a pull request that this leaves out never gets `gates`, and can never be merged: ci.yml's plan leaves out \
         what a change does not reach"
    );

    let on = |pull_request: &str| format!("name: CI\n\non:\n  push:\n{pull_request}\npermissions:\n");
    for whole in
        ["  pull_request:\n", "  pull_request: # every one\n    # No `paths`.\n  workflow_dispatch:\n"]
    {
        assert_eq!(pull_request_filters(&on(whole)), Some(Vec::new()), "{whole}");
    }
    // The first is ci.yml's own, as it was.
    for some in [
        "  pull_request:\n    paths:\n      - \"**\"\n      - \"!**/*.md\"\n",
        "  pull_request:\n    # Why.\n\n    paths-ignore:\n      - \"**/*.md\"\n",
        "  pull_request:\n    paths-ignore: [\"**/*.md\"]\n",
        "  pull_request: { paths-ignore: [\"**/*.md\"] }\n",
        "  workflow_dispatch:\n",
    ] {
        assert_ne!(pull_request_filters(&on(some)), Some(Vec::new()), "{some}");
    }
}

/// The site's scenario and the static checks read the same copy, and CI starts for every piece of it, pushed or in a pull
/// request, so no word is changed that neither reads (#99).
#[test]
fn every_licence_copy_path_is_read_by_the_static_checks_and_is_in_ci_paths() {
    let licence = std::fs::read_to_string(file("web/site/tests/steps/licence.ts"))
        .expect("read web/site/tests/steps/licence.ts");
    let copy_dirs = ts_string_array(&licence, "COPY_DIRS");
    let copy_files = ts_string_array(&licence, "COPY_FILES");
    assert!(
        copy_dirs.len() >= 4 && copy_files.len() >= 4,
        "expected COPY_DIRS and COPY_FILES from licence.ts, got dirs={copy_dirs:?} files={copy_files:?}"
    );
    let kinds = licence.split_once("const COPY_EXT = /\\.(").and_then(|(_, after)| after.split_once(')'));
    let kinds: Vec<&str> = kinds.expect("COPY_EXT in licence.ts").0.split('|').collect();
    assert!(kinds.contains(&"md") && kinds.contains(&"tsx"), "{kinds:?}");
    for dir in &copy_dirs {
        for kind in &kinds {
            let path = format!("{dir}/a/example.{kind}");
            assert!(
                crate::licence_words::read(&path),
                "{path} is copy in licence.ts, unread by licence_words.rs"
            );
        }
    }

    let mut samples = copy_files;
    samples.extend(copy_dirs.iter().map(|dir| licence_sample(dir)));
    for path in &samples {
        assert!(crate::licence_words::read(path), "{path} is copy in licence.ts, unread by licence_words.rs");
    }

    let ci = std::fs::read_to_string(file(".github/workflows/ci.yml")).expect("read ci.yml");
    assert_eq!(pull_request_filters(&ci), Some(Vec::new()), "a pull request with any of them starts CI");
    let push = ci_push_paths(&ci);
    assert!(!push.is_empty(), "ci.yml's list of paths for a push was empty");
    // Every COPY_DIRS tree can hold `.md` (`COPY_EXT`); each must stay re-included after `!**/*.md`.
    for path in &samples {
        assert!(
            ci_paths_include(&push, path),
            "{path} is licence copy but excluded by ci.yml paths {push:?} (often `!**/*.md` without a re-include)"
        );
    }
}
