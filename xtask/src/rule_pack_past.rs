//! The pack's own looks, asked of ast-grep itself: the mistakes that made each of them necessary are still found, and
//! what mended them still passes. The gate tries this at every change, as it has ast-grep in CI, where the job that runs
//! the tests has none: as tests these three printed that they were passed over, and were green there from the day each
//! was written (#1865).

use super::macros::Opened;
use super::spellings::{Rule, WAYS, copy, held, tested};
use super::{PACK, attributes, found_in_either, mended};
use crate::Result;
use crate::temp_folder::TempFolder;

/// Tries all of them with the ast-grep `program` names.
pub(super) fn check(program: &str) -> Result {
    for (tried, look) in [
        ("a file left out under an issue", files_under_an_issue as fn(&str) -> Result),
        ("a rule that stops at a comment under an attribute", comments_under_an_attribute),
        ("a case written another way", cases_written_another_way),
    ] {
        look(program).map_err(|error| {
            format!("asked of ast-grep itself, the pack's look at {tried} is wrong (`xtask/src/rule_pack_past.rs`): {error}")
        })?;
    }
    Ok(())
}

/// That `look` failed, saying each of `parts` and none of `others`.
fn refused(look: Result, parts: &[&str], others: &[&str]) -> Result {
    let Err(said) = look else { return Err(format!("it passes, and was to say {parts:?}").into()) };
    let said = said.to_string();
    if parts.iter().all(|part| said.contains(part)) && !others.iter().any(|other| said.contains(other)) {
        return Ok(());
    }
    Err(format!("it was to say {parts:?} and none of {others:?}, and says: {said}").into())
}

/// An entry put as `""` leaves no file out, in either layout of the list, and one whose only such line is what a macro is
/// given is not mended.
fn files_under_an_issue(program: &str) -> Result {
    let folder = TempFolder::made("listed")?;
    std::fs::write(folder.join("held.rs"), "fn f() { g(); }\n")?;
    std::fs::write(folder.join("asserted.rs"), "fn f() { assert!(g()); }\n")?;
    std::fs::write(folder.join("mended.rs"), "fn f() {}\n")?;
    let opened = Opened::of(&folder, &["held.rs", "asserted.rs", "mended.rs"].map(str::to_owned), PACK)?;
    for ignores in [
        "[held.rs, asserted.rs, mended.rs] # #1396",
        "\n  # #1396\n  - held.rs\n  - asserted.rs\n  - mended.rs",
    ] {
        let rule = format!("id: x\nlanguage: Rust\nrule:\n  pattern: g()\nignores: {ignores}\n");
        let look = |whole: &str, files: &[String]| found_in_either(&folder, &opened, program, whole, files);
        let left_out = look(&rule, &["held.rs", "asserted.rs"].map(str::to_owned))?;
        if !left_out.is_empty() {
            return Err(format!("it was to be left out, and is read: {left_out:?}\n{rule}").into());
        }
        let mended = mended(&rule, look)?;
        if mended != ["mended.rs"] {
            return Err(format!("mended.rs alone is mended, and it says {mended:?}\n{rule}").into());
        }
    }
    Ok(())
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

fn comments_under_an_attribute(program: &str) -> Result {
    let cases = "valid:\n  - fn f() {}\ninvalid:\n  - fn f() { std::env::temp_dir(); }\n";
    let ask = |stop: &str| {
        attributes::check(&[rule("some-rule", &STOPS_AT_A_COMMENT.replace("STOP", stop), cases)], program)
    };
    let (line, block) = ("with `// why`", "with `/* why */`");
    let both = ["rules/some-rule.yml, 2 such answers", line, "in a `#[cfg(test)] mod`, 1 found"];
    refused(ask("neighbor"), &both, &["#[test] fn"])?;
    let past_a_line = "{ not: { any: [{ kind: attribute_item }, { kind: line_comment }] } }";
    refused(ask(past_a_line), &[block], &[line])?;
    ask("{ not: { any: [{ kind: attribute_item }, { kind: line_comment }, { kind: block_comment }] } }")
}

fn rule(name: &str, text: &str, cases: &str) -> Rule {
    Rule { name: name.to_owned(), text: text.to_owned(), cases: cases.to_owned() }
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

/// `one-deadline-for-several-waits` as the first commit of #2006 had it (`50e87ae0`), of one branch and one short case.
const BY_A_NAME_OF_ITS_OWN: [&str; 2] = [
    r"id: one-deadline-for-several-waits
language: Rust
rule:
  pattern: Instant::now() < $DEADLINE
  inside:
    stopBy: end
    any: [{ kind: loop_expression }, { kind: while_expression }]
    inside:
      stopBy: end
      kind: for_expression
      inside:
        stopBy: end
        kind: block
        has: { kind: let_declaration, has: { field: pattern, pattern: $DEADLINE } }
",
    "id: one-deadline-for-several-waits\nvalid: []\ninvalid:\n  \
     - 'fn f() { let deadline = Instant::now() + WITHIN; for id in ids { loop { assert(Instant::now() < deadline); } } }'\n",
];

/// `thread-started-and-let-go` as the first commit of #1743 had it (`285bbdd6`), of one branch, and one of its cases.
const BOUND_TO_NOTHING: [&str; 2] = [
    r"id: thread-started-and-let-go
language: rust
rule:
  pattern: std::thread::spawn($BODY)
  inside:
    any:
      - { kind: expression_statement, regex: ';$' }
      - { kind: let_declaration, has: { field: pattern, regex: '^_$' } }
",
    "id: thread-started-and-let-go\nvalid: []\ninvalid:\n  \
     - 'fn watch_bucket(&self) { std::thread::spawn(move || bucket.probe(&server)); }'\n",
];

/// `test-gives-a-program-a-second` as the first commit of #2027 had it (`3bc3bed0`), of one name and one case. `nthChild`
/// passes over a `_`, so it took the name after one for the first and its value for the second.
const COUNTED_WITHOUT_THE_UNDERSCORE: [&str; 2] = [
    r"id: test-gives-a-program-a-second
language: Rust
utils:
  first: { nthChild: 1 }
  second: { nthChild: 2 }
  short: { regex: '^Duration::from_millis' }
rule:
  kind: let_declaration
  any:
    - all: [{ has: { field: pattern, regex: ^limit$ } }, { has: { field: value, matches: short } }]
    - all:
        - has: { field: pattern, kind: tuple_pattern, has: { matches: first, regex: ^limit$ } }
        - has: { field: value, kind: tuple_expression, has: { all: [{ matches: first }, { matches: short }] } }
    - all:
        - has: { field: pattern, kind: tuple_pattern, has: { matches: second, regex: ^limit$ } }
        - has: { field: value, kind: tuple_expression, has: { all: [{ matches: second }, { matches: short }] } }
",
    "id: test-gives-a-program-a-second\nvalid: []\ninvalid:\n  \
     - 'fn stopped() { let limit = Duration::from_millis(500); }'\n",
];

fn cases_written_another_way(program: &str) -> Result {
    // Of one rule here, which not every way changes: ast-grep calls a copy without a test an error.
    let ask = |rules: &[Rule]| {
        held(rules, |way, copy| {
            if std::fs::read_dir(copy.join("tests"))?.next().is_none() {
                return Ok(());
            }
            tested(program, way, copy)
        })
    };
    for ([text, cases], name, way, written) in [
        (BY_THE_AWAIT, "every-teams-rows-for-one", "before", "self.servers.spreads().map_err(said).await?"),
        (DIRECTLY_ON_THE_AWAIT, "fails-after-the-write", "after", "&project).await.map_err(said)?\n"),
        (BY_A_NAME_OF_ITS_OWN, "one-deadline-for-several-waits", "beside", "let (deadline, _beside) = ("),
        (COUNTED_WITHOUT_THE_UNDERSCORE, "test-gives-a-program-a-second", "second", "let (_, limit) = (0, "),
        (BOUND_TO_NOTHING, "thread-started-and-let-go", "kept", "{ let _kept = std::thread::spawn("),
    ] {
        let missed = [&format!("\"{way}\""), written, &format!("rule {name} to report issues")];
        refused(ask(&[rule(name, text, cases)]), &missed, &[])?;
    }
    for ([text, cases], name, was, is) in [
        (
            BY_A_NAME_OF_ITS_OWN,
            "one-deadline-for-several-waits",
            "pattern: $DEADLINE } }",
            "any: [{ pattern: $DEADLINE }, { has: { stopBy: end, pattern: $DEADLINE } }] } }",
        ),
        (BOUND_TO_NOTHING, "thread-started-and-let-go", "'^_$'", "'^_'"),
    ] {
        ask(&[rule(name, &text.replace(was, is), cases)])?;
    }
    let [text, cases] = COUNTED_WITHOUT_THE_UNDERSCORE;
    let by_the_commas = text
        .replace("{ nthChild: 1 }", "{ not: { follows: { stopBy: end, regex: '^,$' } } }")
        .replace("{ nthChild: 2 }", "{ follows: { stopBy: end, regex: '^,$' } }");
    ask(&[rule("test-gives-a-program-a-second", &by_the_commas, cases)])?;
    let [text, cases] = STATEMENT_BY_STATEMENT;
    let [_, _, _, far, ..] = &WAYS;
    let far_apart = copy(&[rule("provider-answer-dropped", text, cases)], far)?;
    refused(tested(program, far, &far_apart), &["\"far\"", "look back with `stopBy: end`"], &[])?;
    let [text, cases] = BY_THE_AWAIT;
    let mended = text.replace(".await", "");
    ask(&[rule("every-teams-rows-for-one", &mended, cases)])?;
    let let_off = cases.replace("invalid:\n", "invalid:\n  # Let off \"before\": it was once.\n");
    let seen = ask(&[rule("every-teams-rows-for-one", &mended, &let_off)]);
    refused(seen, &["take `# Let off \"before\"` off"], &[])
}

#[cfg(test)]
#[path = "rule_pack_past_tests.rs"]
mod tests;
