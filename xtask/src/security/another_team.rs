//! A test named for another team has one. Two in the review of December 2026 asked as the operator for a project that
//! was nowhere, and one claimed a build as its own team: each would have passed with no check of whose it was at all.

use std::path::Path;

use crate::only_tests_build::TestFiles;

/// What such a test's name holds: `another_teams_build`, `the_other_team`.
const NAMED: &str = "other_team";
/// What its body holds once a team beside the first is in it: one read from text, or an id written out.
const HAS_ANOTHER: [&str; 3] = ["TeamId::parse(", "team(\"", "\"team_"];
/// The first team's own id, which is not another's.
const FIRST: &str = "\"team_default";

pub(super) fn shape(root: &Path, files: &[String], tests: &TestFiles) -> Vec<String> {
    let ours = |file: &&String| (file.starts_with("bins/") || file.starts_with("crates/")) && tests.has(file);
    let read = |file: &String| Some((file.clone(), std::fs::read_to_string(root.join(file)).ok()?));
    files.iter().filter(ours).filter_map(read).flat_map(|(file, text)| problems(&file, &text)).collect()
}

fn problems(file: &str, text: &str) -> Vec<String> {
    let named = text.match_indices(NAMED).filter_map(|(at, _)| test_at(text, at));
    named
        .filter(|test| !HAS_ANOTHER.iter().any(|has| test.body.contains(has)))
        .map(|test| {
            format!(
                "{file}:{}: `{}` has no team but the first: make the other's (`TeamId::parse(\"team_other\")`), and \
                 what it has, so that the test fails once nothing checks whose it is",
                test.line, test.name
            )
        })
        .collect()
}

struct Test<'t> {
    name: &'t str,
    line: usize,
    /// Without the first team's id.
    body: String,
}

/// The test whose name `at` is in; `None` where it is in anything else.
fn test_at(text: &str, at: usize) -> Option<Test<'_>> {
    let start = text.get(..at)?.rfind('\n')? + 1;
    let (before, rest) = text.split_at_checked(start)?;
    let above = before.lines().last()?.trim();
    if !above.starts_with("#[") || !(above.ends_with("test]") || above.contains("test(")) {
        return None;
    }
    let code = rest.trim_start_matches(' ');
    let indent = rest.get(..rest.len() - code.len())?;
    let name = code.strip_prefix("async ").unwrap_or(code).strip_prefix("fn ")?.split('(').next()?;
    // To the brace that closes it, which rustfmt puts under the line it starts on; a comment makes no team.
    let body = code.split(&format!("\n{indent}}}")).next()?;
    let body = body.lines().filter(|line| !line.trim_start().starts_with("//"));
    let body = body.collect::<Vec<_>>().join("\n").replace(FIRST, "");
    Some(Test { name, line: before.lines().count() + 1, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `reads_no_uptime_of_a_project_not_on_the_team` as it was, named as the rule reads names.
    const AS_IT_WAS: &str = r#"
#[tokio::test]
async fn reads_no_uptime_of_another_teams_project() {
    let plane = plane(true).await;
    let (status, answer) = authed(&plane.app, Method::GET, "/v1/projects/blog/uptime", None).await;
    assert_eq!((status, answer["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
}

#[test]
fn moves_a_row() {
    let globex = TeamId::parse("team_globex").unwrap();
}
"#;

    #[test]
    fn refuses_a_test_named_for_another_team_that_makes_none() {
        let found = problems("bins/control-plane/src/http/uptime_tests.rs", AS_IT_WAS);
        let at = "bins/control-plane/src/http/uptime_tests.rs:3: `reads_no_uptime_of_another_teams_project`";
        assert!(found.len() == 1 && found[0].starts_with(at), "{found:?}");
        let first = AS_IT_WAS.replace("plane(true)", "of(\"team_default\")");
        assert_eq!(problems("a_tests.rs", &first).len(), 1, "the first team is not another");
        let said = AS_IT_WAS.replace("    let plane", "    // team(\"globex\") has one.\n    let plane");
        assert_eq!(problems("a_tests.rs", &said).len(), 1, "a comment makes no team");
        let nested = format!("mod tests {{\n{}\n}}\n", AS_IT_WAS.trim().replace('\n', "\n    "));
        assert_eq!(
            problems("a.rs", &nested.replace("mod tests {\n", "mod tests {\n    ")).len(),
            1,
            "{nested}"
        );
    }

    #[test]
    fn takes_one_that_makes_it_and_a_helper_that_is_no_test() {
        for has in
            ["member_of(&state, \"team_other\", \"hubot\")", "TeamId::parse(\"globex\")", "team(\"globex\")"]
        {
            assert_eq!(problems("a_tests.rs", &AS_IT_WAS.replace("plane(true)", has)), Vec::<String>::new());
        }
        let helper = AS_IT_WAS.replace("#[tokio::test]\n", "");
        assert_eq!(problems("a_tests.rs", &helper), Vec::<String>::new());
    }

    #[test]
    fn reads_every_file_that_only_tests_build_and_none_that_ships() {
        let root = crate::temp_folder::TempFolder::new("another-team");
        let files = ["bins/control-plane/src/fixtures.rs", "crates/domain/src/wake_conformance.rs"];
        for file in files {
            std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            std::fs::write(root.join(file), AS_IT_WAS).unwrap();
        }
        let named = files.map(str::to_owned);
        let found = shape(&root, &named, &TestFiles::these(&files));
        assert!(
            found.len() == 2 && files.iter().zip(&found).all(|(file, said)| said.starts_with(file)),
            "{found:?}"
        );
        assert_eq!(shape(&root, &named, &TestFiles::these(&[])), Vec::<String>::new());
    }
}
