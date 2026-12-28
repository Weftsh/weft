use super::{CASES, RULES, counts_comments, files_of, mended, pinned, stems, untested, without_listed};

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn names_a_rule_that_has_no_cases() {
    let rules = names(&["lock-taken-twice", "secret-in-log"]);
    assert_eq!(untested(&rules, &names(&["secret-in-log-test"])), names(&["lock-taken-twice"]));
    assert!(untested(&rules, &names(&["lock-taken-twice-test", "secret-in-log-test"])).is_empty());
}

/// `check` holds every rule to its cases at every change too, so none to a rule has to start this test. One to the pinned
/// release does.
#[test]
fn every_rule_of_weft_s_own_pack_has_its_cases_and_a_release_pinned() {
    let root = crate::own_tree::whole();
    let rules = stems(&root.join(RULES)).unwrap();
    assert!(rules.contains(&"secret-in-log".to_owned()), "the log-redaction lint is in the pack: {rules:?}");
    assert!(untested(&rules, &stems(&root.join(CASES)).unwrap()).is_empty());
    let release = pinned(root).unwrap();
    assert!(release.split('.').all(|part| part.parse::<u32>().is_ok()), "an exact release: {release}");
}

/// Four whole files were left out of this rule as holding no tests, and two of them did (#993): a loop that is no wait
/// takes an ignore line of its own.
#[test]
fn the_rule_on_counted_waits_reads_every_file() {
    let rule = crate::own_tree::file(&format!("{RULES}/test-wait-counted-in-looks.yml"));
    let rule = std::fs::read_to_string(rule).unwrap();
    let narrowed = rule.lines().find(|line| line.starts_with("ignores:") || line.starts_with("files:"));
    assert_eq!(narrowed, None, "it passes over whole files, and the tests written in them");
}

/// Two files under an issue, as `entry-written-apart.yml` lists them, and what it leaves out for good.
const LISTING: &str = r##"id: entry-written-apart
# Under an issue (#1393): what it mends.
ignores:
  - "**/*_tests.rs"
  # The audit trail itself.
  - src/audit.rs
  #
  # #1403
  - src/edge.rs
  #
  # #1395, #1396
  - "src/moving.rs"
  #
rule:
  any:
    # As in #1375.
    - pattern: $A.activity.record($$$E)
"##;

/// `edge.rs` keeps an entry with `done: false` once it is mended, which the rule passes over (its own cases hold that):
/// a search for `activity.record` would have kept it on the list, and the rule off it, for good.
#[test]
fn a_file_left_out_under_an_issue_is_named_once_its_rule_finds_nothing_in_it() {
    let printed =
        r#"{"text":"self.activity.record(entry)","file":"src/moving.rs","ruleId":"entry-written-apart"}"#;
    let looked = |rule: &str, files: &[String]| {
        assert_eq!(files, names(&["src/edge.rs", "src/moving.rs"]), "only what is listed under an issue");
        assert!(!rule.contains("src/edge.rs") && !rule.contains("src/moving.rs"), "it reads them: {rule}");
        files_of(&format!("{printed}\n"))
    };
    assert_eq!(mended(LISTING, looked).unwrap(), names(&["src/edge.rs"]));
    assert_eq!(mended(LISTING, |_, _| files_of("")).unwrap(), names(&["src/edge.rs", "src/moving.rs"]));
    assert!(mended(LISTING, |_, _| files_of("no JSON")).is_err(), "what cannot be read is no file mended");
}

#[test]
fn what_a_rule_leaves_out_for_good_is_not_looked_at() {
    let (whole, listed) = without_listed(LISTING);
    assert_eq!(listed, names(&["src/edge.rs", "src/moving.rs"]));
    assert!(whole.contains("- src/audit.rs") && whole.contains("**/*_tests.rs"), "{whole}");
    assert!(whole.contains("- pattern: $A.activity.record($$$E)"), "an entry of another list stays: {whole}");
    let no_issue = "ignores:\n  # The audit trail itself.\n  - src/audit.rs\nrule:\n  kind: x\n";
    assert!(mended(no_issue, |_, _| panic!("nothing to look at")).unwrap().is_empty());
}

/// A rule in `language` with `line` in it, on its fourth line.
fn rule_with(language: &str, line: &str) -> String {
    format!("id: x\nlanguage: {language}\nrule:\n  {line}\n")
}

/// `first-page-of-a-cloud-list` refused a right lookup by id with a comment above its path (#1726), and in five other
/// rules a comment beside the argument hid the mistake (#1737).
#[test]
fn a_place_that_counts_a_comment_is_refused() {
    let rust = [
        "nthChild: 1",
        "has: { nthChild: 1 }",
        "nthChild: { position: 1, reverse: true }",
        // As `fails-after-the-write` had it: `/* last */` still hid the mistake.
        "nthChild: { position: 1, reverse: true, ofRule: { not: { kind: line_comment } } }",
        "nthChild: { position: 1, ofRule: { any: [{ kind: line_comment }, { kind: block_comment }] } }",
        // No node is both, and not every comment says "last".
        "nthChild: { position: 1, ofRule: { not: { all: [{ kind: line_comment }, { kind: block_comment }] } } }",
        "nthChild: { position: 1, ofRule: { not: { any: [{ kind: line_comment }, { kind: block_comment }], regex: last } } }",
        // What leaves them out stands beside the place, not in it.
        "all: [{ nthChild: 1 }, { not: { any: [{ kind: line_comment }, { kind: block_comment }] } }]",
        "\"nthChild\": 1",
        // Over several lines: it is to be written on one.
        "nthChild:\n    position: 1",
        "nthChild: { position: 1,\n    ofRule: { not: { any: [{ kind: line_comment }, { kind: block_comment }] } } }",
    ];
    for line in rust {
        for language in ["Rust", "rust"] {
            let refused = counts_comments(&rule_with(language, line)).unwrap();
            assert_eq!(refused.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [4], "{language}: {line}");
        }
    }
    for language in ["JavaScript", "TypeScript", "Python"] {
        assert_eq!(counts_comments(&rule_with(language, "nthChild: 2")).unwrap().len(), 1, "{language}");
    }
}

/// A place below text of several lines was taken for more of that text where the text's key stands behind a `- `.
#[test]
fn a_place_below_text_of_several_lines_is_refused() {
    for opens in ["|", ">", "|-", ">-", "|+", ">2", "| # The call."] {
        for (at, rule) in [
            (6, format!("any:\n    - pattern: {opens}\n        f($A)\n      nthChild: 1")),
            (6, format!("any:\n    - pattern: {opens}\n        f($A)\n    - nthChild: 1")),
            (6, format!("any:\n    - pattern: {opens}\n        f($A)\n    -   nthChild: 1")),
            (6, format!("any:\n    - - pattern: {opens}\n          f($A)\n        nthChild: 1")),
            (5, format!("pattern: {opens}\n    f($A)\n  nthChild: 1")),
        ] {
            let refused = counts_comments(&rule_with("Rust", &rule)).unwrap();
            let refused = refused.iter().map(|(line, _)| line - 1).collect::<Vec<_>>();
            assert_eq!(refused, [at], "{rule}");
        }
        // What the text itself says is no place, behind a `- ` neither.
        for rule in [
            format!(
                "any:\n    - pattern: {opens}\n        nthChild: 1\n\n        - nthChild: 1\n      kind: x"
            ),
            format!("any:\n    - {opens}\n      nthChild: 1"),
            format!("note: {opens}\n    nthChild: 1"),
        ] {
            assert_eq!(counts_comments(&rule_with("Rust", &rule)).unwrap(), [], "{rule}");
        }
    }
}

#[test]
fn a_place_counted_without_the_comments_passes() {
    let passes = [
        // `first-page-of-a-cloud-list` as it was mended, `let-go-port-python`, and `test-sleeps-a-fixed-time-javascript`.
        (
            "Rust",
            "nthChild: { position: 1, ofRule: { not: { any: [{ kind: line_comment }, { kind: block_comment }] } } }",
        ),
        (
            "Rust",
            "has: { nthChild: { position: 1, ofRule: { not: { any: [{ kind: line_comment }, { kind: block_comment }] } } } }",
        ),
        ("Python", "nthChild: { position: 1, reverse: true, ofRule: { not: { kind: comment } } }"),
        ("JavaScript", "nthChild: { position: 2, ofRule: { not: { kind: comment } } }"),
        (
            "Python",
            "nthChild: { position: 1, ofRule: { regex: '[},]', not: { kind: comment } } } # not nthChild: 1",
        ),
        // The word in a comment or in what a rule says is no place.
        ("Rust", "# nthChild: 1 counts a comment."),
        ("Rust", "kind: arguments # nthChild: 1 counts a comment."),
        ("Rust", "note: |\n    With nthChild: 1 a comment is a place.\n\n    So is it with nthChild: 2."),
    ];
    for (language, line) in passes {
        assert_eq!(counts_comments(&rule_with(language, line)).unwrap(), [], "{language}: {line}");
    }
}

#[test]
fn a_refused_place_is_told_what_to_write_in_its_language() {
    let told = |language, line| counts_comments(&rule_with(language, line)).unwrap().remove(0).1;
    // Every way ast-grep takes for Rust.
    for rust in ["Rust", "rust", "rs", "\"Rust\"", "'rs'", "Rust # The agent's."] {
        assert_eq!(
            told(rust, "nthChild: 1"),
            "nthChild: { position: 1, ofRule: { not: { any: [{ kind: line_comment }, { kind: block_comment }] } } }",
            "{rust}"
        );
    }
    assert_eq!(
        told("Python", "nthChild: 1"),
        "nthChild: { position: 1, ofRule: { not: { kind: comment } } }"
    );
}
