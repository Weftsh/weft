use super::*;

fn found(line: &str) -> Vec<String> {
    let files = ["bins/router/src/serve_session_tests.rs", "specs/features/preview-sign-in.feature"];
    let files: Vec<_> = files.iter().map(|file| (*file).to_owned()).collect();
    let tests =
        functions("#[test]\nfn refuses_a_grant_another_key_signed() {}\nasync fn helper() {}").collect();
    let feature = "  Scenario: A sign-in link that leaks opens nothing in another browser\n";
    let scenarios = [(files[1].clone(), feature.to_owned())];
    let read = |file: &String| match file.as_str() {
        "bins/router/src/serve_session_tests.rs" => {
            "const HEAD_WITHIN_ALL: u8 = 1;\nimpl Waits { const REAL: u8 = 2; }"
        }
        _ => "",
    };
    problems(line, &files, &tests, &scenarios, |file| read(file).to_owned())
}

#[test]
fn passes_a_row_whose_test_scenario_and_file_are_there() {
    let row = "| Opening a preview | A grant (0014) | `refuses_a_grant_another_key_signed` \
               (`bins/router/src/serve_session_tests.rs`); `preview-sign-in.feature`, \"A sign-in link that leaks \
               opens nothing in another browser\" | An hour |";
    assert_eq!(found(row), Vec::<String>::new());
}

/// The row as it stood once the fix to an agent token's scope had replaced the test it names.
#[test]
fn refuses_a_test_that_is_no_longer_there() {
    let row = "| Reaching production | Refused (0030) | `a_body_that_cannot_be_read_is_taken_to_touch_production` | |";
    let said = found(row);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("a_body_that_cannot_be_read_is_taken_to_touch_production"), "{said:?}");
}

#[test]
fn refuses_a_scenario_and_a_file_that_are_no_longer_there() {
    let row = "| A | B (`bins/router/src/gone.rs`) | `preview-sign-in.feature`, \"One nobody wrote\" | |";
    let said = found(row);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].contains("gone.rs") && said[1].contains("One nobody wrote"), "{said:?}");
}

/// The row on slow clients as it stood once #1806 had moved the router's limits to a file of their own.
#[test]
fn refuses_a_constant_the_file_it_is_placed_in_does_not_have() {
    let row = "| Slow clients | closed after as long (`HEAD_WITHIN` in `serve_session_tests.rs`), on every listener | |";
    let said = found(row);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("`HEAD_WITHIN`") && said[0].contains("serve_session_tests.rs"), "{said:?}");
}

#[test]
fn passes_a_constant_the_file_it_is_placed_in_has() {
    let row = "| Slow clients | (`Waits::REAL` in `bins/router/src/serve_session_tests.rs`) | |";
    assert_eq!(found(row), Vec::<String>::new());
}

/// A file that only ends in the same letters is another file.
#[test]
fn takes_a_name_only_from_a_folder_on() {
    assert!(names("bins/router/src/serve.rs", "serve.rs"));
    assert!(!names("bins/router/src/preserve.rs", "serve.rs"));
}

/// What stops a threat may name a system call; only the column of tests names tests.
#[test]
fn reads_tests_from_their_own_column() {
    assert_eq!(found("| Escape | seccomp refuses `perf_event_open` | none yet | |"), Vec::<String>::new());
}
