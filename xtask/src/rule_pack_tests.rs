use super::{
    CASES, RULES, counts_comments, files_of, found, mended, pinned, stems, untested, version, without_listed,
};
use crate::temp_folder::TempFolder;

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
    let (whole, listed) = without_listed(LISTING).unwrap();
    assert_eq!(listed, names(&["src/edge.rs", "src/moving.rs"]));
    assert!(whole.contains("- src/audit.rs") && whole.contains("**/*_tests.rs"), "{whole}");
    assert!(whole.contains("- pattern: $A.activity.record($$$E)"), "an entry of another list stays: {whole}");
    let no_issue = "ignores:\n  # The audit trail itself.\n  - src/audit.rs\nrule:\n  kind: x\n";
    assert!(mended(no_issue, |_, _| panic!("nothing to look at")).unwrap().is_empty());
}

/// A comment with an issue behind an entry was passed over, and so was every list on one line: nobody was told once such
/// a file was mended.
#[test]
fn a_comment_with_an_issue_counts_above_an_entry_and_beside_it_in_any_layout() {
    let cases: [(&str, &[&str], &str); 11] = [
        ("ignores:\n  - \"a.rs\" # #1396\n  - b.rs\n", &["a.rs"], "ignores:\n  - \"\" # #1396\n  - b.rs\n"),
        ("ignores: [\"a.rs\", 'b.rs'] # #1396\n", &["a.rs", "b.rs"], "ignores: [\"\", \"\"] # #1396\n"),
        ("\"ignores\": [a.rs, # #1396\n  b.rs]\n", &["a.rs"], "\"ignores\": [\"\", # #1396\n  b.rs]\n"),
        (
            "ignores: [\n  # #1396\n  a.rs, b.rs,\n  # For good.\n  c.rs]\n",
            &["a.rs", "b.rs"],
            "ignores: [\n  # #1396\n  \"\", \"\",\n  # For good.\n  c.rs]\n",
        ),
        ("ignores:\n  # #1396\n  [a.rs]\n", &["a.rs"], "ignores:\n  # #1396\n  [\"\"]\n"),
        // What stands beside one says nothing of the next, and takes nothing from what stands above them.
        (
            "ignores:\n- a.rs\n# #1\n- b.rs # Why.\n- c.rs\n",
            &["b.rs", "c.rs"],
            "ignores:\n- a.rs\n# #1\n- \"\" # Why.\n- \"\"\n",
        ),
        (
            "ignores:\n  # Why.\n  - a.rs # #1\n  - b.rs\n",
            &["a.rs"],
            "ignores:\n  # Why.\n  - \"\" # #1\n  - b.rs\n",
        ),
        (
            "ignores:\n  - |- # #1\n    a.rs\n  - 'b\n    c' # #2\n  - d\n",
            &["a.rs"],
            "ignores:\n  - \"\"\n  - 'b\n    c' # #2\n  - d\n",
        ),
        (
            "ignores:\n  - \"é#.rs\" # #1\n  - \"b # #2\"\n",
            &["é#.rs"],
            "ignores:\n  - \"\" # #1\n  - \"b # #2\"\n",
        ),
        // Of the key, and of another list.
        ("# #1\nignores: # #2\n  - a.rs\n", &[], "# #1\nignores: # #2\n  - a.rs\n"),
        (
            "files:\n  - a.rs # #1\nrule:\n  ignores: [b.rs] # #2\n",
            &[],
            "files:\n  - a.rs # #1\nrule:\n  ignores: [b.rs] # #2\n",
        ),
    ];
    for (rule, left_out, asked) in cases {
        let (whole, listed) = without_listed(rule).unwrap();
        assert_eq!((whole.as_str(), listed), (asked, names(left_out)), "{rule}");
    }
}

/// ast-grep takes `glob` with `caseInsensitive` for an entry too. Under an issue it was passed over: the rule left the
/// file out, and nobody was ever told to take it off.
#[test]
fn an_entry_under_an_issue_that_is_not_a_text_is_refused() {
    let cases = [
        ("ignores:\n  # #1396\n  - glob: held.rs\n    caseInsensitive: true\n", 3),
        ("ignores:\n  - glob: held.rs # #1396\n", 2),
        ("ignores:\n  # #1396\n  - a.rs\n  - glob: held.rs\n", 4),
        ("ignores: [a.rs, { glob: held.rs }] # #1396\n", 1),
        ("ignores:\n  # #1396\n  - [held.rs]\n", 3),
    ];
    for (rule, line) in cases {
        let said = mended(rule, |_, _| files_of("")).map_err(|error| error.to_string());
        assert_eq!(said, Err(format!("line {line}: write an entry under an issue as a path")), "{rule}");
    }
    for for_good in [
        "ignores:\n  - glob: held.rs\n    caseInsensitive: true\n",
        "ignores:\n  # #1396\n  - a.rs\n  # For good.\n  - glob: held.rs\n",
        "ignores:\n  - a.rs # #1396\n  - glob: held.rs # Why.\n",
    ] {
        let (whole, _) = without_listed(for_good).unwrap();
        assert!(whole.contains("- glob: held.rs"), "it stays as it is written: {whole}");
    }
}

/// With ast-grep itself, so passed over where it is not installed: an entry put as `""` leaves no file out.
#[test]
fn a_file_under_an_issue_is_read_in_either_layout() {
    if version("ast-grep").is_none() {
        eprintln!("SKIPPED: ast-grep is not installed here");
        return;
    }
    let folder = TempFolder::new("listed-test");
    std::fs::write(folder.join("held.rs"), "fn f() { g(); }\n").unwrap();
    std::fs::write(folder.join("mended.rs"), "fn f() {}\n").unwrap();
    for ignores in ["[held.rs, mended.rs] # #1396", "\n  # #1396\n  - held.rs\n  - mended.rs"] {
        let rule = format!("id: x\nlanguage: Rust\nrule:\n  pattern: g()\nignores: {ignores}\n");
        let look = |whole: &str, files: &[String]| found(&folder, "ast-grep", whole, files);
        assert_eq!(look(&rule, &names(&["held.rs"])).unwrap(), names(&[]), "it is left out: {rule}");
        assert_eq!(mended(&rule, look).unwrap(), names(&["mended.rs"]), "{rule}");
    }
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
        "nthChild:\n    position: 1",
        "? nthChild\n  : 1",
        "'nthChild':\n    1",
        "nthChild:\n    position: 1\n    ofRule:\n      not:\n        any:\n          - kind: line_comment",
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

#[test]
fn a_place_in_what_an_anchor_names_is_refused_once_where_it_is_written() {
    let rule = "any:\n    - &counted\n      kind: x\n      nthChild: 1\n    - has: *counted\n    - *counted\n    - nthChild: 2";
    let refused = counts_comments(&rule_with("Rust", rule)).unwrap();
    assert_eq!(refused.iter().map(|(line, _)| *line).collect::<Vec<_>>(), [7, 10]);
}

#[test]
fn a_rule_that_cannot_be_read_is_an_error_with_its_file_and_line() {
    let root = TempFolder::new("unread-rule-test");
    std::fs::create_dir_all(root.join(RULES)).unwrap();
    std::fs::write(root.join(RULES).join("x.yml"), "id: x\nrule: [\nkind: y\n").unwrap();
    let said = super::places(&root).unwrap_err().to_string();
    assert!(said.starts_with(&format!("{RULES}/x.yml: line 2: ")), "{said}");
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
        ("Rust", "pattern: \"a\n    nthChild: 1\""),
        ("Rust", "kind: nthChild"),
        // Over several lines too.
        (
            "Rust",
            "nthChild: { position: 1,\n    ofRule: { not: { any: [{ kind: line_comment }, { kind: block_comment }] } } }",
        ),
        (
            "Rust",
            "nthChild:\n    position: 1\n    ofRule:\n      not:\n        any:\n          - kind: line_comment\n          - kind: block_comment",
        ),
        ("Python", "nthChild:\n    ofRule:\n      not:\n        kind: \"comment\" # Any.\n    position: 1"),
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
