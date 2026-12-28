use super::*;
use crate::scan::{Strings, at_the_edges, in_every_layout};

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

/// A script of the site's that holds `code`.
fn script(code: &str) -> (&'static str, &str) {
    (SCRIPT.0, code)
}

#[test]
fn reads_a_tool_or_a_path_however_the_call_is_written() {
    for code in [
        "const sizes = answersOf(\"size\", \"No answer.\");",
        "const sizes = answersOf(\n  // Why.\n  /* Which. */ \"size\",\n);",
        "const sizes = answersOf<Map<string, () => Size>> (\"size\");",
        "await fetch(`/api/tools/size`);",
        "await fetch(`/api/tools/size?source=${from}`, {});",
        "await fetch(\n  \"/api/tools/size\",\n);",
        "await fetch(\n  \"/api/tools/size\"\n);",
        "await fetch(\"/api/tools/size?source=\" + from);",
    ] {
        let refused = found(&[], &[STARTS, script(code), MODULE, ROUTE, HANDLER, ADAPTER]);
        assert_eq!(refused.len(), 3, "{code}: {refused:?}");
        assert!(refused.iter().all(|problem| problem.ends_with(LIST)), "{code}: {refused:?}");
        assert_eq!(
            found(&[], &[STARTS, script(code), MODULE]),
            [
                "web/site/src/scripts/size.ts: fetches \"/api/tools/size\", which no file of the control plane names"
            ],
            "{code}"
        );
    }
}

#[test]
fn refuses_a_call_that_does_not_say_what_it_asks() {
    // `/api/tools/` stands before what is not known, and is served.
    let route = (ROUTE.0, "const ALL: &str = \"/api/tools/\";\nconst SIZE: &str = \"/api/tools/size\";\n");
    for code in [
        "const sizes = answersOf(SIZE, \"No answer.\");",
        "const sizes = answersOf<Size>(SIZE, \"No answer.\");",
        "const sizes = answersOf<Size>(`size`, \"No answer.\");",
        "const sizes = answersOf(\"si\" + \"ze\", \"No answer.\");",
        "const sizes = answersOf<Size>(big ? \"size\" : \"sizes\");",
        "await fetch(`/api/tools/${tool}?source=web-widget`, {});",
        "await fetch(`/api/tools/size${more}`);",
        "await fetch(\"/api/tools/\" + tool);",
        "await fetch(`/api/tools/` + tool);",
        "await fetch(\"/api/tools/size\"\n  + more, {});",
    ] {
        let refused = found(&[TOOLS], &[STARTS, script(code), MODULE, route]);
        assert_eq!(refused.len(), 1, "{code}: {refused:?}");
        assert!(refused[0].starts_with("web/site/src/scripts/size.ts: "), "{refused:?}");
        assert!(refused[0].contains("does not say"), "{refused:?}");
    }
}

#[test]
fn passes_over_the_declaration_an_import_and_a_comment() {
    for code in [
        "import { answersOf } from \"./tool-answers.ts\";",
        "// answersOf(SIZE), fetch(\"/api/gone\")",
        "/** `answersOf(SIZE)` asks, as fetch(`/api/tools/${tool}`) did.\n * answersOf<Size>(SIZE) */",
        "f(/* answersOf(SIZE) */);",
    ] {
        assert!(found(&[], &[STARTS, script(code), MODULE]).is_empty(), "{code}");
    }
}

#[test]
fn finds_a_file_that_a_template_literal_names() {
    let page = ("web/site/tests/new.ts", "readFileSync(new URL(`../../../docs/new.md`, import.meta.url));");
    let refused = found(&[], &[STARTS, page, NEW]);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused[0].starts_with("docs/new.md: web/site/tests/new.ts names it"), "{refused:?}");
}

#[test]
fn refuses_a_path_out_of_web_that_is_not_said_whole() {
    for code in [
        "readFileSync(new URL(\"../../../docs/\" + name, import.meta.url));",
        "readFileSync(new URL(`../../../docs/${name}.md`, import.meta.url));",
        "readFileSync(new URL(`../../../docs/`\n  + name, import.meta.url));",
        "readFileSync(new URL(`../../../${name}`, import.meta.url));",
        "readFileSync(new URL(\"../../../../\" + name, import.meta.url));",
        "readFileSync(new URL(`../../../web${name}`, import.meta.url));",
    ] {
        let refused = found(&[], &[STARTS, ("web/site/tests/new.ts", code), NEW]);
        assert_eq!(refused.len(), 1, "{code}: {refused:?}");
        assert!(refused[0].starts_with("web/site/tests/new.ts: names "), "{refused:?}");
        assert!(refused[0].contains("does not say"), "{refused:?}");
    }
}

#[test]
fn passes_over_a_path_not_said_whole_that_stays_in_web_or_is_in_a_comment() {
    for code in [
        "readFileSync(new URL(`../../dist${SHARE_IMAGE.path}`, import.meta.url));",
        "readFileSync(new URL(\"../../\" + name, import.meta.url));",
        "// new URL(`../../../docs/${name}`)\n/* \"../../../docs/\" + name */",
        "import text from \"../../../docs/gone.md?raw\" + more;",
    ] {
        assert!(found(&[], &[STARTS, ("web/site/tests/new.ts", code), NEW]).is_empty(), "{code}");
    }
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

/// Whether `asked` finds the tool `vps-size` in a script, its comments read out as `answers_the_site` does, or says that
/// it cannot read a call there.
fn finds_or_says_unread(text: &str) -> bool {
    let (paths, unread) = asked(&strip_all_ts_comments(text));
    paths.iter().any(|path| path == "tools/vps-size") || !unread.is_empty()
}

#[test]
fn sees_a_call_in_every_layout() {
    in_every_layout("answersOf<T>(\"vps-size\", \"m\")", "\"vps-size\"", &[], finds_or_says_unread);
    let elsewhere = [("by a name", "`fetch(SAID)` goes to many places that are not the API")];
    let path = "\"/api/tools/vps-size\"";
    in_every_layout(&format!("fetch({path})"), path, &elsewhere, finds_or_says_unread);
}

#[test]
fn takes_the_repository_as_it_is() {
    let root = crate::own_tree::whole();
    let refused = shape(root, &crate::scan::repo_files(root).unwrap());
    assert!(refused.is_empty(), "{refused:#?}");
}
