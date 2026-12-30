use serde_json::json;

use super::{Pattern, Suite, given, started};

fn patterns(scripts: &serde_json::Value, program: &str) -> Vec<Pattern> {
    read_of(scripts, program).unwrap()
}

fn read_of(scripts: &serde_json::Value, program: &str) -> Result<Vec<Pattern>, String> {
    let mut found = Vec::new();
    let read = |file: &str| if file == "web/a/tests/run.mjs" { program.to_owned() } else { String::new() };
    given(scripts.as_object().unwrap(), "test", &mut Vec::new(), &read, "web/a", &mut found)?;
    Ok(found)
}

fn takes(patterns: &[Pattern], file: &str) -> bool {
    patterns.iter().any(|pattern| pattern.takes(file))
}

#[test]
fn a_pattern_takes_what_sh_makes_of_it() {
    let found = patterns(&json!({ "test": "node --test src/*.test.ts src/tools/**/*.test.ts" }), "");
    for file in ["web/a/src/x.test.ts", "web/a/src/tools/one/x.test.ts"] {
        assert!(takes(&found, file), "{file}");
    }
    for file in [
        "web/a/src/x.test.tsx",
        "web/a/src/tools/x.test.ts",
        "web/a/src/tools/one/two/x.test.ts",
        "web/b/src/x.test.ts",
    ] {
        assert!(!takes(&found, file), "{file}");
    }
}

/// In quotes it reaches node as it stands, whose `**` is any number of folders.
#[test]
fn a_pattern_in_quotes_takes_what_node_makes_of_it() {
    let found = patterns(&json!({ "test": "node --test 'src/**/*.test.ts'" }), "");
    for file in ["web/a/src/x.test.ts", "web/a/src/one/x.test.ts", "web/a/src/one/two/x.test.ts"] {
        assert!(takes(&found, file), "{file}");
    }
    assert!(!takes(&found, "web/a/x.test.ts"));
}

#[test]
fn finds_the_patterns_of_the_scripts_and_programs_a_script_starts() {
    let scripts = json!({
        "test": "pnpm run test:unit && bddgen & A=b node --test ../../tools/x.test.mjs && wait $! && node tests/run.mjs",
        "test:unit": "node --experimental-strip-types --test src/*.test.ts && pnpm run test",
        "live": "node --test live/*.test.ts",
    });
    let program = "// spawn(node, [\"--test\", \"old/*.test.ts\"])\nrun(process.execPath, [\"--test\", \"tests/b/*.test.ts\"], {});";
    let found = patterns(&scripts, program);
    let texts: Vec<&str> = found.iter().map(|pattern| pattern.text.as_str()).collect();
    assert_eq!(texts, ["web/a/src/*.test.ts", "tools/x.test.mjs", "web/a/tests/b/*.test.ts"]);
    assert_eq!(started("run(\"a\", [\"b\"])"), Vec::<String>::new());
}

/// It was read as one that starts nothing, so its files were said to be run by nothing.
#[test]
fn a_script_that_is_no_text_is_said() {
    for scripts in
        [json!({ "test": 1 }), json!({ "test": "pnpm run unit", "unit": ["node --test x.test.ts"] })]
    {
        let said = read_of(&scripts, "").unwrap_err();
        assert!(
            said.starts_with("web/a/package.json: its script `") && said.ends_with("is no text"),
            "{said}"
        );
    }
}

/// A suite that no gate starts would pass its files as run.
#[test]
fn a_gate_starts_every_suite() {
    let gates = [
        include_str!("app_sdk.rs"),
        include_str!("dashboard.rs"),
        include_str!("site.rs"),
        include_str!("web_lint.rs"),
    ];
    for suite in Suite::ALL {
        let started = [format!("Suite::{suite:?}.run("), format!("Suite::{suite:?}.at(")];
        assert!(gates.iter().any(|gate| started.iter().any(|call| gate.contains(call))), "{suite:?}");
    }
}
