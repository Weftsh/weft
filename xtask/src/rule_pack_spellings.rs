//! The rule pack's cases, written another way. A rule is written from the line that was wrong, and its cases held that
//! spelling alone: `every-teams-rows-for-one` looked for `placements().await`, passed its own test, and let
//! `placements().map_err(unavailable).await` through (#1517). So each case of a Rust rule that awaits something is
//! written in three other everyday ways as well, and one that names something with a long function after it, and the rule
//! has to refuse those too. The rules of the other languages are not asked: `await` stands in front there.

use std::path::Path;
use std::process::Command;

use regex_lite::Regex;

use super::yaml::{self, Held, Node};
use super::{CASES, RULES, for_rust, stems};
use crate::Result;
use crate::temp_folder::TempFolder;

/// ast-grep's project in the copy.
const PROJECT: &str = "ruleDirs: [rules]\ntestConfigs: [{ testDir: tests }]\n";
/// How a comment above or beside a case begins that lets it off one of the ways: `# Let off "bound": <why>`.
const LET_OFF: &str = "Let off ";
/// What "far" puts after a case's first `let`, this many times: a rule that called itself for each statement took ast-grep down at
/// some 330 of them (#1758).
const STATEMENT: &str = " note(1);";
const STATEMENTS: usize = 400;

/// One everyday way to write the same thing.
pub(super) struct Way {
    name: &'static str,
    /// What it does, for whoever has to mend a rule.
    does: &'static str,
    of: fn(&str) -> String,
}

pub(super) const WAYS: [Way; 4] = [
    Way { name: "after", does: "`X.await?` as `X.await.map_err(said)?`", of: after },
    Way { name: "before", does: "`X.await?` as `X.map_err(said).await?`", of: before },
    Way { name: "bound", does: "`let P = X.await?;` as `let asked = X.await; let P = asked?;`", of: bound },
    Way { name: "far", does: "400 statements after the first `let P = X;`", of: far },
];

/// A rule of the pack, as its two files have it.
pub(super) struct Rule {
    pub(super) name: String,
    pub(super) text: String,
    pub(super) cases: String,
}

/// The code of a case of a rule, and the ways the comments above it and beside it let it off.
#[derive(Debug, PartialEq)]
pub(super) struct Case {
    pub(super) code: String,
    let_off: Vec<String>,
}

/// Every Rust rule of the pack in `root`.
pub(super) fn rust_rules(root: &Path) -> Result<Vec<Rule>> {
    let mut rules = Vec::new();
    for name in stems(&root.join(RULES))? {
        let text = std::fs::read_to_string(root.join(RULES).join(format!("{name}.yml")))?;
        if for_rust(&text).map_err(|error| format!("{RULES}/{name}.yml: {error}"))? {
            let cases = std::fs::read_to_string(root.join(CASES).join(format!("{name}-test.yml")))?;
            rules.push(Rule { name, text, cases });
        }
    }
    Ok(rules)
}

/// Holds each of the Rust `rules` to its cases in each of the ways.
pub(super) fn check(rules: &[Rule], program: &str) -> Result {
    held(rules, |way, copy| tested(program, way, copy))
}

/// Asks `tested` of each way at once, and says what every one of them found.
pub(super) fn held(rules: &[Rule], tested: impl Fn(&Way, &Path) -> Result + Sync) -> Result {
    let found: Vec<String> = std::thread::scope(|threads| {
        let asked = WAYS.each_ref().map(|way| {
            let tested = &tested;
            threads.spawn(move || {
                let copy = copy(rules, way).map_err(|error| error.to_string())?;
                tested(way, &copy).map_err(|error| error.to_string())
            })
        });
        let stopped = || Err("the look at the rules' cases in other spellings stopped short".to_owned());
        asked.into_iter().filter_map(|way| way.join().unwrap_or_else(|_| stopped()).err()).collect()
    });
    if found.is_empty() { Ok(()) } else { Err(found.join("\n").into()) }
}

/// A folder with the rules that have a case this way changes, each with those cases alone. One that is let off has to
/// pass: once the rule does see it, the comment has to go.
pub(super) fn copy(rules: &[Rule], way: &Way) -> Result<TempFolder> {
    let folder = TempFolder::made("spellings")?;
    std::fs::write(folder.join("sgconfig.yml"), PROJECT)?;
    for part in ["rules", "tests"] {
        std::fs::create_dir(folder.join(part))?;
    }
    for Rule { name, text, cases } in rules {
        let (mut valid, mut invalid) = (String::new(), String::new());
        for case in listed(cases, "invalid").map_err(|error| format!("{CASES}/{name}-test.yml: {error}"))? {
            let let_off = case.let_off.iter().any(|name| name == way.name);
            let written = (way.of)(&case.code);
            if written != case.code {
                // As JSON, which is YAML too, whatever the code holds.
                let written = format!("  - {}\n", serde_json::to_string(&written)?);
                if let_off { &mut valid } else { &mut invalid }.push_str(&written);
            } else if let_off {
                let (way, case) = (way.name, case.code);
                return Err(format!(
                    "{CASES}/{name}-test.yml lets this case off \"{way}\", which leaves it as it is: take the \
                     comment off\n{case}"
                )
                .into());
            }
        }
        if !valid.is_empty() || !invalid.is_empty() {
            std::fs::write(folder.join(format!("rules/{name}.yml")), text)?;
            let list =
                |cases: String| if cases.is_empty() { " []\n".to_owned() } else { format!("\n{cases}") };
            let cases = format!("id: {name}\nvalid:{}invalid:{}", list(valid), list(invalid));
            std::fs::write(folder.join(format!("tests/{name}-test.yml")), cases)?;
        }
    }
    Ok(folder)
}

/// Has ast-grep test the copy in `folder`.
pub(super) fn tested(program: &str, way: &Way, folder: &Path) -> Result {
    let output = Command::new(program)
        .args(["test", "--skip-snapshot-tests", "--config"])
        .arg(folder.join("sgconfig.yml"))
        .output()?;
    let printed = String::from_utf8_lossy(&output.stdout);
    if output.status.success() {
        return all_ran(way, &printed, std::fs::read_dir(folder.join("tests"))?.count());
    }
    Err(told(way, &printed, &String::from_utf8_lossy(&output.stderr)).into())
}

/// That ast-grep ran the test of each of the `held` rules in the copy, by the `Running 2 tests` it prints: one it did not
/// look at is no rule that held.
fn all_ran(way: &Way, printed: &str, held: usize) -> Result {
    let count = |line: &str| line.strip_prefix("Running ")?.strip_suffix(" tests")?.parse::<usize>().ok();
    let ran = printed.lines().find_map(count);
    if ran == Some(held) {
        return Ok(());
    }
    let ran = ran.map_or_else(|| "does not say how many it ran".to_owned(), |ran| format!("ran {ran}"));
    Err(format!(
        "the copy of the pack's rules with their cases written another way, \"{}\", holds {held} to test, and \
         ast-grep {ran}",
        way.name
    )
    .into())
}

/// What to say of a test that failed: `[Missing]` in what ast-grep printed is a case the rule passes, `[Noisy]` one that
/// was let off and that it refuses, each with the rule and the case.
fn told(way: &Way, printed: &str, error: &str) -> String {
    let Way { name, does, .. } = way;
    let printed = printed.replace(&STATEMENT.repeat(STATEMENTS), " ..");
    let cases: Vec<_> = printed.lines().filter(|line| !line.starts_with("PASS ")).collect();
    let mut said = format!("the cases of the pack's rules written another way, \"{name}\" ({does}):\n");
    said.push_str(cases.join("\n").trim());
    let (missing, noisy) = (printed.contains("[Missing]"), printed.contains("[Noisy]"));
    if missing {
        said.push_str(&format!(
            "\n[Missing] is the same mistake, and the rule passes it: mend the rule so that it goes by the call and not \
             by what stands directly after its `.await`; `mail-failure-ends-the-pass.yml` shows how. Where no rule can \
             see it, or it is no longer the mistake, say so on the line above the case: `# {LET_OFF}\"{name}\": <why>`"
        ));
    }
    if noisy {
        said.push_str(&format!(
            "\n[Noisy] is a case let off that the rule does see: take `# {LET_OFF}\"{name}\"` off the line above it"
        ));
    }
    if !missing && !noisy {
        said.push_str(error);
    }
    if error.contains("overflowed its stack") {
        said.push_str(
            "\nA rule calls itself for each statement it goes back over, and ast-grep ends without its name: look back \
             with `stopBy: end` instead; `provider-answer-dropped.yml` shows how",
        );
    }
    said
}

/// The cases under `list`, `valid` or `invalid`, of a rule's test file. A list without one is an error: the rule would be
/// asked nothing, and nobody would know.
pub(super) fn listed(test: &str, list: &str) -> Result<Vec<Case>> {
    let test = yaml::read(test)?;
    match test.at(list).map(|list| &list.held) {
        Some(Held::List(cases)) if !cases.is_empty() => cases.iter().map(case).collect(),
        _ => Err(format!("it has no case under `{list}:`").into()),
    }
}

/// The case that `item` of a list is.
fn case(item: &Node) -> Result<Case> {
    let code = item.text().ok_or_else(|| format!("line {}: a case is a text", item.line))?.to_owned();
    let mut let_off = Vec::new();
    for said in item.above.iter().chain(&item.beside).map(|comment| comment.trim()) {
        if let Some(words) = said.strip_prefix(LET_OFF) {
            let_off.push(way_let_off(words).ok_or_else(|| {
                let ways = WAYS.map(|way| way.name).join("\", \"");
                format!("`# {said}` is not `# {LET_OFF}\"<way>\": <why>`, of \"{ways}\"")
            })?);
        }
    }
    Ok(Case { code, let_off })
}

/// The way named in `"bound": <why>`, where it is one and a reason follows.
fn way_let_off(words: &str) -> Option<String> {
    let (name, why) = words.strip_prefix('"')?.split_once("\":")?;
    (WAYS.iter().any(|way| way.name == name) && !why.trim().is_empty()).then(|| name.to_owned())
}

/// `case` with a failure turned into another after each `.await` that something is done with.
fn after(case: &str) -> String {
    at_each_await(case, |next| {
        let next = next.trim_start();
        let turned = next.starts_with('?') || next.starts_with('.') && !next.starts_with(".map_err");
        if turned { ".await.map_err(said)" } else { ".await" }
    })
}

/// `case` with the failure turned into another before each `.await?`, on what is awaited.
fn before(case: &str) -> String {
    at_each_await(
        case,
        |next| if next.trim_start().starts_with('?') { ".map_err(said).await" } else { ".await" },
    )
}

/// `case` with `put`, given what follows, in place of each `.await`.
fn at_each_await(case: &str, put: impl Fn(&str) -> &'static str) -> String {
    let mut parts = case.split(".await");
    let mut written = parts.next().unwrap_or_default().to_owned();
    for next in parts {
        written.push_str(put(next));
        written.push_str(next);
    }
    written
}

/// `case` with what is awaited in a `let` given a name first, and the rest done with that name.
fn bound(case: &str) -> String {
    let awaited = Regex::new(r"let ([^=;{}\n]+?) = ([^;{}]*?)\.await\s*([?.][^;{}]*);");
    awaited.map_or_else(
        |_| case.to_owned(),
        |awaited| awaited.replace_all(case, "let asked = $2.await; let $1 = asked$3;").into_owned(),
    )
}

/// `case` with a long function between its first `let` and what comes after it.
fn far(case: &str) -> String {
    let named = Regex::new(r"let [^;{}]*;");
    let put = format!("${{0}}{}", STATEMENT.repeat(STATEMENTS));
    named.map_or_else(|_| case.to_owned(), |named| named.replace(case, put.as_str()).into_owned())
}

#[cfg(test)]
#[path = "rule_pack_spellings_tests.rs"]
mod tests;
