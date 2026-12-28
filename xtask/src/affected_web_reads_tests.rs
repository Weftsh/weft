use super::*;
use crate::scan::{Strings, at_the_edges};

const PAGE: (&str, &str) =
    ("web/site/src/pages/new.astro", "---\nimport text from \"../../../../docs/new.md?raw\";\n---\n");
const NEW: (&str, &str) = ("docs/new.md", "# New\n");
const STARTS: (&str, &str) = (CONFIG, "command: BIN ?? \"../../target/debug/weft-control-plane\",");
const SCRIPT: (&str, &str) =
    ("web/site/src/scripts/size.ts", "await fetch(\"/api/tools/size?source=web-widget\", {");
/// The same tool, asked as the site's own scripts do: with the module that sends the request beside it.
const ASKED: (&str, &str) =
    ("web/site/src/scripts/size.ts", "const sizes = answersOf<Size>(\n  \"size\",\n  \"No answer.\",\n);");
const MODULE: (&str, &str) = (
    "web/site/src/scripts/tool-answers.ts",
    "await fetch(`/api/tools/${tool}?source=web-widget`, {});\nexport function answersOf<Answer>(tool: string) {}",
);
const ROUTE: (&str, &str) =
    ("bins/control-plane/src/http/tools/mod.rs", "const SIZE: &str = \"/api/tools/size\";\n");
const HANDLER: (&str, &str) = (
    "bins/control-plane/src/http/tools/size.rs",
    "use weft_adapter_posthog::APP;\nuse weft_adapter_size_table::{Report, read};\n",
);
const ADAPTER: (&str, &str) = ("crates/adapters/size-table/src/lib.rs", "pub fn read() {}\n");
const TOOLS: &str = "bins/control-plane/src/http/tools/";

fn found(inputs: &[&str], tree: &[(&str, &str)]) -> Vec<String> {
    let files: Vec<String> = tree.iter().map(|(file, _)| (*file).to_owned()).collect();
    problems(&files, inputs, |file| {
        tree.iter().find(|(there, _)| *there == file).map(|(_, text)| (*text).to_owned())
    })
}

#[test]
fn refuses_a_file_a_page_imports_until_it_is_listed() {
    let tree = [STARTS, PAGE, NEW];
    assert_eq!(
        found(&["web/site/"], &tree),
        [
            "docs/new.md: web/site/src/pages/new.astro names it, and a change to it alone does not run the site's gate: \
          add it to `SITE_INPUTS` in xtask/src/affected_web.rs"
        ]
    );
    assert!(found(&["web/site/", "docs/new.md"], &tree).is_empty());
}

#[test]
fn passes_over_a_path_inside_web_and_one_that_is_no_file() {
    let page = ("web/site/src/a.ts", "import \"../../ui/a\";\nimport \"../../../docs/gone.md\";");
    assert!(found(&["web/site/"], &[STARTS, page, ("web/ui/a", ""), NEW]).is_empty());
}

#[test]
fn refuses_what_answers_a_page_and_the_adapter_it_hands_on_from_until_they_are_listed() {
    for script in [SCRIPT, ASKED] {
        let tree = [STARTS, script, MODULE, ROUTE, HANDLER, ADAPTER];
        let refused = found(&[], &tree);
        assert_eq!(refused.len(), 3, "{refused:?}");
        for (problem, (file, _)) in refused.iter().zip([ROUTE, HANDLER, ADAPTER]) {
            assert!(problem.starts_with(&format!("{file}: ")) && problem.ends_with(LIST), "{problem}");
        }
        assert!(found(&[TOOLS, "crates/adapters/size-table/"], &tree).is_empty());
    }
}

#[test]
fn refuses_a_fetched_path_that_nobody_serves_with_the_script_that_fetches_it() {
    let refused = [
        "web/site/src/scripts/size.ts: fetches \"/api/tools/size\", which no file of the control plane names",
    ];
    assert_eq!(found(&[], &[STARTS, SCRIPT]), refused);
    assert_eq!(found(&[], &[STARTS, ASKED, MODULE]), refused);
    // A test of the control plane's asks for the path, and serves nothing.
    let asks = ("bins/control-plane/src/http/tools/size_tests.rs", ROUTE.1);
    assert_eq!(found(&[], &[STARTS, SCRIPT, asks]), refused);
}

#[test]
fn says_what_keeps_it_from_looking() {
    let other = (CONFIG, "command: \"../../target/debug/weft-tools\",");
    for tree in [&[other, SCRIPT, ROUTE][..], &[SCRIPT, ROUTE]] {
        let refused = found(&[TOOLS], tree);
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(refused[0].starts_with("web/site/playwright.config.ts: starts "), "{refused:?}");
    }
    assert_eq!(
        found(&[TOOLS], &[STARTS, SCRIPT, ROUTE, HANDLER]),
        ["bins/control-plane/src/http/tools/size.rs: uses weft_adapter_size_table, and there is no \
          crates/adapters/size-table/src/lib.rs"]
    );
}

#[test]
fn is_not_misled_by_a_quote_a_comment_or_a_string() {
    let strings = Strings::Read("a route is named in a string");
    at_the_edges(ROUTE.1.trim_end(), strings, |text| names(text, "\"/api/tools/size\""));
    let strings = Strings::Read("a line of a string that uses an adapter is in no file there is");
    at_the_edges("use weft_adapter_size_table::read;", strings, |text| adapters(text).contains("size_table"));
}

#[test]
fn takes_the_repository_as_it_is() {
    let root = crate::own_tree::whole();
    let refused = shape(root, &crate::scan::repo_files(root).unwrap());
    assert!(refused.is_empty(), "{refused:#?}");
}
