use std::path::Path;

use super::{CASES, RULES, pinned, stems, untested};

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn names_a_rule_that_has_no_cases() {
    let rules = names(&["lock-taken-twice", "secret-in-log"]);
    assert_eq!(untested(&rules, &names(&["secret-in-log-test"])), names(&["lock-taken-twice"]));
    assert!(untested(&rules, &names(&["lock-taken-twice-test", "secret-in-log-test"])).is_empty());
}

#[test]
fn every_rule_of_weft_s_own_pack_has_its_cases_and_a_release_pinned() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let rules = stems(&root.join(RULES)).unwrap();
    assert!(rules.contains(&"secret-in-log".to_owned()), "the log-redaction lint is in the pack: {rules:?}");
    assert!(untested(&rules, &stems(&root.join(CASES)).unwrap()).is_empty());
    let release = pinned(&root).unwrap();
    assert!(release.split('.').all(|part| part.parse::<u32>().is_ok()), "an exact release: {release}");
}

/// Four whole files were left out of this rule as holding no tests, and two of them did (#993): a loop that is no wait
/// takes an ignore line of its own.
#[test]
fn the_rule_on_counted_waits_reads_every_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let rule = std::fs::read_to_string(root.join(RULES).join("test-wait-counted-in-looks.yml")).unwrap();
    let narrowed = rule.lines().find(|line| line.starts_with("ignores:") || line.starts_with("files:"));
    assert_eq!(narrowed, None, "it passes over whole files, and the tests written in them");
}
