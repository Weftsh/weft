use std::collections::BTreeMap;

use super::{ITSELF, Rule, check, of_its_cases, places, told, under_attributes, written};
use crate::scan::{Strings, at_the_edges};
use crate::temp_folder::TempFolder;

#[test]
fn puts_the_comment_under_each_attribute_and_under_nothing_else() {
    let case = "#[cfg(test)] mod tests {\n    #[doc = \"]\"]\n    #[test]\n    fn t() { let v = a[0]; }\n}";
    let written = "#[cfg(test)]\n// why\n mod tests {\n    #[doc = \"]\"]\n// why\n\n    #[test]\n// why\n\n    \
                   fn t() { let v = a[0]; }\n}";
    assert_eq!(under_attributes(case, "// why\n"), written);
    for left in ["#![allow(dead_code)]", "f(\"#[cfg(test)]\");", "// As in #[test].\nfn f() {}", "fn f() {}"]
    {
        assert_eq!(under_attributes(left, "// why\n"), left);
    }
}

#[test]
fn a_quote_a_comment_or_a_string_hides_no_attribute() {
    at_the_edges("#[cfg(test)]\nmod tests {}", Strings::Skipped, |text| {
        under_attributes(text, "// why\n") != text
    });
}

#[test]
fn a_case_to_refuse_is_asked_in_a_test_too_and_a_right_one_only_with_an_attribute() {
    let named = |case, refused| places(case, refused).into_iter().map(|(place, _)| place).collect::<Vec<_>>();
    let all = [ITSELF, "in a `#[test] fn`", "in a `#[cfg(test)] mod`"];
    assert_eq!(named("fn f() {}", true), all);
    assert_eq!(named("#[must_use] fn f() {}", true), all);
    assert_eq!(named("#[must_use] fn f() {}", false), [ITSELF]);
    assert!(named("fn f() { g(\"#[test]\"); }", false).is_empty());
    let [_, (_, test), (_, module)] = places("fn f() {}", true).try_into().unwrap();
    assert_eq!(test[0], "#[test]\n fn asked() {\nfn f() {}\n}\n");
    assert_eq!(test[1], "#[test]\n// why\n fn asked() {\nfn f() {}\n}\n");
    assert_eq!(module[2], "#[cfg(test)]\n/* why */\n mod asked {\nfn f() {}\n}\n");
}

#[test]
fn a_rule_looks_at_its_own_cases_whichever_files_it_is_for() {
    let rule = "id: some-rule\nfiles:\n  - bins/**\n# Why.\nignores:\n- \"**/tests/**\"\nrule:\n  kind: x\n";
    let own = "id: some-rule\nrule:\n  kind: x\nfiles: [\"asked/some-rule/**\"]\n";
    assert_eq!(of_its_cases("some-rule", rule).unwrap(), own);
}

/// `files` and `ignores` were known by a plain key at the start of a line alone, and one in quotes kept the rule from its
/// own cases.
#[test]
fn a_rule_looks_at_its_own_cases_however_its_files_are_written() {
    let own = "id: x\nrule:\n  files: y\nfiles: [\"asked/x/**\"]\n";
    for rule in [
        "id: x\n\"ignores\":\n  - asked/**\n'files': [\n  bins/**,\n]\nrule:\n  files: y\n",
        "id: x\nfiles: [bins/**,\ncrates/**]\nrule:\n  files: y\nignores : [\nasked/**\n]",
        "id: x\n? ignores\n: - asked/**\nrule:\n  files: y\n",
    ] {
        assert_eq!(of_its_cases("x", rule).unwrap(), own, "{rule}");
    }
}

fn rule(text: &str) -> Rule {
    let cases = "valid:\n  - fn f() {}\ninvalid:\n  - fn f() { std::env::temp_dir(); }\n";
    Rule { name: "some-rule".to_owned(), text: text.to_owned(), cases: cases.to_owned() }
}

#[test]
fn a_rule_that_sees_none_of_its_cases_fails_and_does_not_pass_as_the_same() {
    let folder = TempFolder::new("attributes-test");
    let asked = written(&[rule("id: some-rule\n")], &folder).unwrap();
    let said = told(&asked, &[].into()).unwrap_err().to_string();
    assert!(said.contains("found nothing in a case") && said.contains("some-rule: fn f()"), "{said}");
    let everywhere = asked.iter().flat_map(|asked| asked.files.clone()).map(|file| (file, 1)).collect();
    told(&asked, &everywhere).unwrap();
}

/// What `told` compares, held where ast-grep is not installed too, as in CI.
#[test]
fn a_rule_that_finds_less_with_a_comment_under_an_attribute_is_named() {
    let folder = TempFolder::new("attributes-told-test");
    let asked = written(&[rule("id: some-rule\n")], &folder).unwrap();
    let without = asked.iter().map(|asked| (asked.files[0].clone(), 1)).collect();
    let said = told(&asked, &without).unwrap_err().to_string();
    assert!(said.contains("rules/some-rule.yml, 4 such answers"), "{said}");
    assert!(
        said.contains("in a `#[test] fn`, 0 found with `// why` under the attribute and 1 without"),
        "{said}"
    );
}

/// The way it went in #1761: right lines turned red under a comment, and only there.
#[test]
fn a_rule_that_finds_more_with_a_comment_under_an_attribute_is_named() {
    let folder = TempFolder::new("attributes-more-test");
    let asked = written(&[rule("id: some-rule\n")], &folder).unwrap();
    let mut with: BTreeMap<String, usize> =
        asked.iter().flat_map(|asked| asked.files.clone()).map(|file| (file, 1)).collect();
    for asked in asked.iter().filter(|asked| asked.place != ITSELF) {
        with.remove(&asked.files[0]);
    }
    let said = told(&asked, &with).unwrap_err().to_string();
    assert!(said.contains("rules/some-rule.yml, 4 such answers"), "{said}");
    assert!(
        said.contains("in a `#[test] fn`, 1 found with `// why` under the attribute and 0 without"),
        "{said}"
    );
}

/// `shared-temp-folder` as it was until #1767, of the module alone, with `STOP` where it says how far it looks back.
const STOPS_AT_A_COMMENT: &str = r"id: some-rule
language: rust
severity: error
message: no
rule:
  pattern: std::env::temp_dir()
  not:
    inside:
      stopBy: end
      kind: mod_item
      follows:
        stopBy: STOP
        kind: attribute_item
        regex: ^#\[cfg\(test\)\]$
files:
  - bins/**
";

/// With ast-grep itself, so passed over where it is not installed, as the pack is there.
#[test]
fn a_rule_that_stops_at_a_comment_under_an_attribute_is_named() {
    if super::super::version("ast-grep").is_none() {
        eprintln!("SKIPPED: ast-grep is not installed here");
        return;
    }
    let ask = |stop: &str| check(&[rule(&STOPS_AT_A_COMMENT.replace("STOP", stop))], "ast-grep");
    let (line, block) = ("with `// why`", "with `/* why */`");
    let said = ask("neighbor").unwrap_err().to_string();
    assert!(said.contains("rules/some-rule.yml, 2 such answers") && said.contains(line), "{said}");
    assert!(said.contains("in a `#[cfg(test)] mod`, 1 found") && !said.contains("#[test] fn"), "{said}");
    let said = ask("{ not: { any: [{ kind: attribute_item }, { kind: line_comment }] } }").unwrap_err();
    let said = said.to_string();
    assert!(said.contains(block) && !said.contains(line), "{said}");
    ask("{ not: { any: [{ kind: attribute_item }, { kind: line_comment }, { kind: block_comment }] } }")
        .unwrap();
}
