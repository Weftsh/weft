use super::*;

const READER: &str = "crates/adapters/config-vercel/src/platform.rs";
const SCHEMA: &str = "\nconst SCHEMA: &str = include_str!(\"../../../../skills/weft/platform.schema.json\");";
const NEVER: &str = "here=.\nnever=\"docs specs *.md\"\n";

fn said(script: &str, file: &str, text: &str) -> Vec<String> {
    problems(script, &[(file.to_owned(), text.to_owned())])
}

/// The schema whose change alone passed as walked.
#[test]
fn refuses_a_file_compiled_in_that_is_said_never_to_ship() {
    assert_eq!(said(NEVER, READER, SCHEMA), Vec::<String>::new());
    let found = said(&NEVER.replace("docs", "skills"), READER, SCHEMA);
    let [problem] = found.as_slice() else { panic!("{found:?}") };
    assert!(
        problem.starts_with(&format!("{READER}:2: compiles in skills/weft/platform.schema.json")),
        "{problem}"
    );
}

#[test]
fn reads_every_way_to_name_a_file() {
    for (text, path) in [
        ("include_bytes!(\n    \"../../../../docs/a.md\"\n)", "docs/a.md"),
        ("include!(\"../../../../docs/a.md\")", "docs/a.md"),
        ("include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../../docs/a.md\"))", "docs/a.md"),
        ("include_str!(\"../../../../CHANGELOG.md\")", "CHANGELOG.md"),
    ] {
        let found = said(NEVER, READER, text);
        let named = format!("compiles in {path},");
        assert!(matches!(found.as_slice(), [one] if one.contains(&named)), "{text}: {found:?}");
    }
}

#[test]
fn passes_what_ships_and_what_only_tests_read() {
    for text in [
        "include_str!(\"../docs/a.md\")",
        "include_str!(\"../../../../web/app-sdk/src/index.mjs\")",
        "include_str!(concat!(\"mcp_skills_content/\", $name, \".md\"))",
        "include!(concat!(env!(\"OUT_DIR\"), \"/checks.rs\"))",
    ] {
        assert_eq!(said(NEVER, READER, text), Vec::<String>::new(), "{text}");
    }
    let model = "include_str!(\"../../../specs/tla/Lifecycle.tla\")";
    assert_eq!(said(NEVER, "crates/domain/src/lifecycle_conformance.rs", model), Vec::<String>::new());
}

#[test]
fn refuses_a_script_whose_list_is_not_found() {
    assert_eq!(said("here=.\n", READER, "").len(), 1);
}
