use std::path::Path;

use super::{differences, shape};

const GUIDE: &str = "\
| `needs-qa` | pull request | QA tester |

## The scripts

What they are.

| Script | Who uses it | When |
| --- | --- | --- |
| `claim.py` | Every agent | Before it begins |

## Limits

| `other.py` | is | no row of theirs |
";

fn found(files: &[&str]) -> Vec<String> {
    differences(GUIDE, &files.iter().map(|&file| file.to_owned()).collect::<Vec<_>>())
}

#[test]
fn the_repos_own_table_and_scripts_agree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let files = crate::scan::repo_files(&root).unwrap();
    assert!(files.iter().any(|file| file == "tools/factory/claim.py"));
    assert_eq!(shape(&root, &files), Vec::<String>::new());
}

#[test]
fn a_script_with_its_row_and_its_tests_passes() {
    let files = ["tools/factory/claim.py", "tools/factory/claim_test.py", "tools/lib/main-runs.sh"];
    assert_eq!(found(&files), Vec::<String>::new());
}

#[test]
fn a_script_missing_from_the_table_is_refused() {
    let found = found(&["tools/factory/claim.py", "tools/factory/other.py"]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("tools/factory/other.py has no row"), "{found:?}");
}

#[test]
fn a_row_for_a_script_that_is_not_there_is_refused() {
    let found = found(&["tools/factory/claim_test.py"]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("a row for `claim.py`"), "{found:?}");
}

#[test]
fn a_guide_without_the_table_names_every_script() {
    let files = ["tools/factory/claim.py".to_owned()];
    assert_eq!(differences("# The factory\n", &files).len(), 1);
}
