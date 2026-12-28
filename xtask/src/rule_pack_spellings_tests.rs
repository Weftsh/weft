use std::path::Path;

use super::{Case, Rule, WAYS, after, all_ran, before, bound, copy, far, held, listed, tested, told};
use crate::Result;

#[test]
fn turns_the_failure_into_another_after_each_await() {
    assert_eq!(after("let v = views(&state).await?;"), "let v = views(&state).await.map_err(said)?;");
    assert_eq!(
        after("store.ask().await.is_ok_and(|a| a)"),
        "store.ask().await.map_err(said).is_ok_and(|a| a)"
    );
    assert_eq!(after("f(a.await?, b.await?)"), "f(a.await.map_err(said)?, b.await.map_err(said)?)");
    assert_eq!(
        after("read()\n        .await\n        .unwrap_or(false)"),
        "read()\n        .await.map_err(said)\n        .unwrap_or(false)"
    );
    assert_eq!(after("read()\n    .await\n    ?;"), "read()\n    .await.map_err(said)\n    ?;");
    for left in [
        "views().await.map_err(unavailable)?",
        "views()\n    .await\n    .map_err(unavailable)?",
        "views(&state).await }",
        "views(&state).await\n}",
        "let read = views().await;",
    ] {
        assert_eq!(after(left), left);
    }
}

#[test]
fn turns_the_failure_into_another_before_each_await_that_is_passed_on() {
    let written = "let placements = self.servers.placements().map_err(said).await?;";
    assert_eq!(before("let placements = self.servers.placements().await?;"), written);
    for left in ["store.ask().await.is_ok_and(|a| a)", "views(&state).await }"] {
        assert_eq!(before(left), left);
    }
}

#[test]
fn gives_what_is_awaited_a_name_first() {
    let written = "let asked = self.servers.moving().await; let moving = asked?;";
    assert_eq!(bound("let moving = self.servers.moving().await?;"), written);
    let over_lines =
        "let down: Map<Id, Takedown> = state\n    .taken_down()\n    .await\n    .map_err(E::from)?;";
    let written = "let asked = state\n    .taken_down()\n    .await; let down: Map<Id, Takedown> = asked.map_err(E::from)?;";
    assert_eq!(bound(over_lines), written, "the `.` of the next step is on a line of its own");
    let dropped = "let _ = provider.destroy(&t, &id).await.map_err(|e| e.to_string());";
    let written = "let asked = provider.destroy(&t, &id).await; let _ = asked.map_err(|e| e.to_string());";
    assert_eq!(bound(dropped), written);
    for left in
        ["let read = views().await;", "views().await?;", "let Ok(v) = views().await? else { return };"]
    {
        assert_eq!(bound(left), left);
    }
}

#[test]
fn a_case_that_awaits_nothing_stays_as_it_is() {
    for case in ["fn f() { let v = answers.recv()?; v.ok(); }", "let awaited = self.awaited?;"] {
        assert!([after, before, bound].iter().all(|way| way(case) == case), "{case}");
    }
}

#[test]
fn puts_a_long_function_after_the_first_name() {
    let long = " note(1);".repeat(400);
    assert_eq!(far("let a = b; let c = a; drop(c);"), format!("let a = b;{long} let c = a; drop(c);"));
    for left in ["fn f(a: A) { drop(a); }", "if let Some(a) = b { drop(a); }"] {
        assert_eq!(far(left), left);
    }
    let printed = format!("[Missing] none found in: let a = b;{long} drop(a);");
    let said = told(&WAYS[3], &printed, "");
    assert!(said.contains("let a = b; .. drop(a);") && !said.contains("note(1)"), "{said}");
}

const TEST: &str = r#"id: some-rule
valid:
  # Let off "after": of no case to refuse.
  - fn passes() { a.await?; }
invalid:
  # As it was (#1).
  - fn one() { a.await?; }
  # Let off "bound": a name says nothing.
  # Let off "after": nor does this.
  - |
    async fn two() {
        // Read first.

        b.await?;
    }
  - 'fn three() {}'
"#;

#[test]
fn reads_the_cases_to_refuse_and_what_lets_each_off() {
    let case = |text: &str, ways: &[&str]| Case {
        text: text.to_owned(),
        let_off: ways.iter().map(|way| (*way).to_owned()).collect(),
    };
    let two = "  - |\n    async fn two() {\n        // Read first.\n\n        b.await?;\n    }\n";
    let cases = [
        case("  - fn one() { a.await?; }\n", &[]),
        case(two, &["bound", "after"]),
        case("  - 'fn three() {}'\n", &[]),
    ];
    assert_eq!(listed(TEST, "invalid").unwrap(), cases);
}

#[test]
fn letting_a_case_off_names_a_way_and_says_why() {
    for comment in
        [r#"Let off "bound":"#, r#"Let off "bound" by name"#, r#"Let off "aftre": why"#, "Let off after: why"]
    {
        let refused =
            listed(&format!("invalid:\n  # {comment}\n  - a.await?\n"), "invalid").unwrap_err().to_string();
        assert!(refused.contains(comment) && refused.contains("before"), "{refused}");
    }
}

/// Each is YAML that ast-grep reads: the first two are the review's of #1742.
#[test]
fn cases_laid_out_another_way_are_refused_and_not_passed_over() {
    for (cases, line) in [
        ("invalid:\n- fn f() { a.await?; }\n", "- fn f()"),
        ("invalid:\n    - fn f() { a.await?; }\n", "    - fn f()"),
        ("invalid:\n  - fn f() { a.await?; }\n   # Fine.\n  -\n    fn g() {}\n", "`  -`"),
        ("invalid:\n  # Nothing.\n\n", "no case"),
        ("invalid: []\n", "no case"),
        ("invalid: ['fn f() { a.await?; }']\n", "no case"),
        ("valid:\n  - fn f() {}\n", "no case"),
    ] {
        let refused = copy(&[rule("some-rule", "", cases)], &WAYS[0]).unwrap_err().to_string();
        assert!(refused.contains("some-rule-test.yml") && refused.contains(line), "{line} in {refused}");
    }
    let after_the_list = format!("{TEST}# Of no list.\nother:\n- one\n");
    assert_eq!(listed(&after_the_list, "invalid").unwrap(), listed(TEST, "invalid").unwrap());
}

fn rule(name: &str, text: &str, cases: &str) -> Rule {
    Rule { name: name.to_owned(), text: text.to_owned(), cases: cases.to_owned() }
}

#[test]
fn a_case_let_off_has_to_pass_and_one_as_it_was_is_left_out() {
    let [after, before, bound, _] = &WAYS;
    let cases_in = |way| {
        let copy = copy(&[rule("some-rule", "id: some-rule\n", TEST)], way).unwrap();
        assert_eq!(std::fs::read_to_string(copy.join("rules/some-rule.yml")).unwrap(), "id: some-rule\n");
        std::fs::read_to_string(copy.join("tests/some-rule-test.yml")).unwrap()
    };
    let said = cases_in(after);
    let (valid, invalid) = said.split_once("invalid:").unwrap();
    assert!(valid.contains("fn two()") && valid.contains("b.await.map_err(said)?"), "{said}");
    assert_eq!(invalid, "\n  - fn one() { a.await.map_err(said)?; }\n");
    let said = cases_in(before);
    assert!(said.starts_with("id: some-rule\nvalid: []\ninvalid:\n  - fn one()"), "{said}");
    assert!(said.contains("b.map_err(said).await?") && !said.contains("three"), "{said}");
    let refused = copy(&[rule("some-rule", "", TEST)], bound).unwrap_err().to_string();
    assert!(
        refused.contains("some-rule-test.yml") && refused.contains("fn two()"),
        "it has no `let`: {refused}"
    );
}

/// What ast-grep 0.51.3 prints of a copy with one case the rule passes.
const PRINTED: &str = "Running 2 tests\nPASS lock-taken-twice  ...\n\n----------- Case Details -----------\n\
    [Missing] Expect rule every-teams-rows-for-one to report issues, but none found in:\n\n  \
    fn f() { let spreads = self.servers.spreads().map_err(said).await?; }\n\n\
    FAIL every-teams-rows-for-one  M\n";

#[test]
fn says_which_rule_passes_what_and_how_to_mend_it() {
    let [_, before, bound, _] = &WAYS;
    let said = told(before, PRINTED, "Error: test failed");
    for part in [
        "\"before\"",
        "every-teams-rows-for-one",
        "self.servers.spreads().map_err(said).await?",
        "goes by the call and not by what stands directly after its `.await`",
        "`mail-failure-ends-the-pass.yml` shows how",
    ] {
        assert!(said.contains(part), "{part} in {said}");
    }
    assert!(!said.contains("lock-taken-twice") && !said.contains("[Noisy] is"), "{said}");
    let said = told(bound, &PRINTED.replace("[Missing]", "[Noisy]"), "");
    assert!(said.contains("take `# Let off \"bound\"` off") && !said.contains("mend the rule"), "{said}");
    assert!(told(bound, "", "no such rule").contains("no such rule"), "what stopped it is said");
}

#[test]
fn tests_that_did_not_run_fail_the_check() {
    let [after, ..] = &WAYS;
    all_ran(after, PRINTED, 2).unwrap();
    for (printed, held) in [(PRINTED, 3), (PRINTED, 1), ("", 2), ("Running some tests\n", 2)] {
        let said = all_ran(after, printed, held).unwrap_err().to_string();
        assert!(said.contains("\"after\"") && said.contains(&format!("holds {held}")), "{said}");
    }
}

/// `true` ends well and prints nothing, as an ast-grep would that looked at no test and said so nowhere.
#[test]
fn a_program_that_ends_well_and_ran_nothing_fails_the_check() {
    let [after, ..] = &WAYS;
    let copy = copy(&[rule("some-rule", "id: some-rule\n", TEST)], after).unwrap();
    let said = tested("true", after, &copy).unwrap_err().to_string();
    assert!(said.contains("holds 1"), "{said}");
}

#[test]
fn one_way_that_is_missed_fails_the_check() {
    let one = |missed: &'static str| {
        held(&[], move |way: &super::Way, _: &Path| -> Result {
            if way.name == missed { Err(format!("missed {missed}").into()) } else { Ok(()) }
        })
    };
    for way in &WAYS {
        assert_eq!(one(way.name).unwrap_err().to_string(), format!("missed {}", way.name));
    }
    one("none").unwrap();
}

/// `every-teams-rows-for-one` as the first commit of #1517 had it (`ab0c51fa`), and one of its cases.
const BY_THE_AWAIT: [&str; 2] = [
    "id: every-teams-rows-for-one\nlanguage: rust\nrule:\n  any:\n    - pattern: $STORE.moving().await\n    \
     - pattern: $STORE.placements().await\n    - pattern: $STORE.spreads().await\n",
    "id: every-teams-rows-for-one\nvalid: []\ninvalid:\n  \
     - fn f() { let spreads = self.servers.spreads().await?; }\n",
];

/// `fails-after-the-write` as it was until #1723 (`5ed2bcf3`), and its second case.
const DIRECTLY_ON_THE_AWAIT: [&str; 2] = [
    r"id: fails-after-the-write
language: rust
rule:
  kind: try_expression
  has:
    kind: await_expression
  inside:
    stopBy:
      kind: function_item
    not:
      any:
        - kind: function_item
        - kind: match_arm
        - kind: else_clause
    follows:
      stopBy: end
      has:
        stopBy: end
        pattern: writing($$$WRITE)
",
    r"id: fails-after-the-write
valid: []
invalid:
  - |
    async fn start(state: State) -> Result<Response, Failure> {
        let revision = writing(state.builds().deploy(&project)).await?.0;
        if branch == project.production_branch
            && let Some(domain) = super::canonical::verified_domain(&state, &project).await?
        {
            view.url = domain;
        }
        Ok(view)
    }
",
];

/// `provider-answer-dropped` as the first commit of #1758 had it (`2f8da9e3`), of one branch and one case.
const STATEMENT_BY_STATEMENT: [&str; 2] = [
    r"id: provider-answer-dropped
language: Rust
utils:
  answer-by-name:
    kind: identifier
    pattern: $ASKED
    matches: named-last
  named-last:
    any:
      - follows:
          any:
            - kind: let_declaration
              all:
                - has: { field: pattern, pattern: $ASKED }
                - has: { field: value, kind: await_expression }
            - { not: { matches: names-it }, matches: named-last }
      - not: { follows: { regex: '' } }
        inside: { not: { kind: function_item }, matches: named-last }
  names-it:
    kind: let_declaration
    has: { field: pattern, any: [{ pattern: $ASKED }, { has: { stopBy: end, pattern: $ASKED } }] }
rule: { pattern: drop($ANSWER), has: { field: arguments, has: { matches: answer-by-name } } }
",
    "id: provider-answer-dropped\nvalid: []\ninvalid:\n  \
     - 'async fn f() { let asked = provider.destroy(&t, &id).await; drop(asked); }'\n",
];

/// With ast-grep itself, so passed over where it is not installed, as the pack is there.
#[test]
fn the_past_mistakes_are_found() {
    if super::super::version("ast-grep").is_none() {
        eprintln!("SKIPPED: ast-grep is not installed here");
        return;
    }
    let ask = |rules: &[Rule]| held(rules, |way, copy| tested("ast-grep", way, copy));
    for ([text, cases], name, way, written) in [
        (BY_THE_AWAIT, "every-teams-rows-for-one", "before", "self.servers.spreads().map_err(said).await?"),
        (DIRECTLY_ON_THE_AWAIT, "fails-after-the-write", "after", "&project).await.map_err(said)?\n"),
    ] {
        let missed = ask(&[rule(name, text, cases)]).unwrap_err().to_string();
        let found = missed.contains(&format!("\"{way}\"")) && missed.contains(written);
        assert!(found && missed.contains(&format!("rule {name} to report issues")), "{missed}");
    }
    let [text, cases] = STATEMENT_BY_STATEMENT;
    let far = &WAYS[3];
    let far_apart = copy(&[rule("provider-answer-dropped", text, cases)], far).unwrap();
    let ended = tested("ast-grep", far, &far_apart).unwrap_err().to_string();
    assert!(ended.contains("\"far\"") && ended.contains("look back with `stopBy: end`"), "{ended}");
    let mended = BY_THE_AWAIT[0].replace(".await", "");
    ask(&[rule("every-teams-rows-for-one", &mended, BY_THE_AWAIT[1])]).unwrap();
    let let_off = BY_THE_AWAIT[1].replace("invalid:\n", "invalid:\n  # Let off \"before\": it was once.\n");
    let seen = ask(&[rule("every-teams-rows-for-one", &mended, &let_off)]).unwrap_err().to_string();
    assert!(seen.contains("take `# Let off \"before\"` off"), "{seen}");
}
