//! The rule pack's cases, asked again with a comment under an attribute. A comment is a node of its own to ast-grep, so a
//! rule that asks what an item `follows` stops at it: under `#[cfg(test)]`, a line of why turned right lines red in 14
//! rules, and no case of theirs had one (#1761). So every case to refuse of a Rust rule is put in a test and in a tests'
//! module, and every case with an attribute of its own is taken as it is; each is read without a comment under the
//! attribute and with one of either kind, and the rule has to say the same.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use super::macros::arguments;
use super::spellings::{Rule, listed};
use super::{CASES, RULES, files_of, looked};
use crate::Result;
use crate::team_sql::rust::code_only;
use crate::temp_folder::TempFolder;

/// What stands under the attribute, the first to compare the others with.
const UNDER: [(&str, &str); 3] = [("nothing", ""), ("`// why`", "// why\n"), ("`/* why */`", "/* why */\n")];

/// A case in one place, and the files that hold it, one for each of `UNDER`.
#[derive(Debug)]
struct Asked {
    rule: String,
    place: &'static str,
    case: String,
    /// Whether the rule has to find something in the first of them, or this look sees nothing.
    seen: bool,
    files: [String; 3],
}

/// Holds each of the Rust `rules` to one answer for each of its cases, whatever stands under an attribute.
pub(super) fn check(rules: &[Rule], program: &str) -> Result {
    let folder = TempFolder::made("attributes")?;
    let asked = written(rules, &folder)?;
    let output = Command::new(program)
        .args(["scan", "--config", "sgconfig.yml", "--json=stream", "asked"])
        .current_dir(&*folder)
        .output()?;
    looked(program, &output)?;
    let mut found = BTreeMap::<String, usize>::new();
    for file in files_of(&String::from_utf8_lossy(&output.stdout))? {
        *found.entry(file).or_default() += 1;
    }
    told(&asked, &found)
}

/// Writes the rules to `folder`, each to look at its own cases alone, and those cases.
fn written(rules: &[Rule], folder: &Path) -> Result<Vec<Asked>> {
    std::fs::create_dir(folder.join("rules"))?;
    std::fs::write(folder.join("sgconfig.yml"), "ruleDirs: [rules]\n")?;
    let mut asked = Vec::new();
    for Rule { name, text, cases } in rules {
        std::fs::write(folder.join(format!("rules/{name}.yml")), of_its_cases(name, text))?;
        std::fs::create_dir_all(folder.join("asked").join(name))?;
        for (list, refused) in [("invalid", true), ("valid", false)] {
            let of_file = |error| format!("{CASES}/{name}-test.yml: {error}");
            for case in listed(cases, list).map_err(of_file)? {
                let case = code(&case.text).map_err(of_file)?;
                for (place, texts) in places(&case, refused) {
                    let at = asked.len();
                    // A case with no attribute is the same three times, and read once.
                    let files = [0, 1, 2].map(|under| {
                        let same = texts.iter().position(|text| Some(text) == texts.get(under));
                        format!("asked/{name}/{at}-{}.rs", same.unwrap_or(under))
                    });
                    for (file, text) in files.iter().zip(&texts) {
                        std::fs::write(folder.join(file), text)?;
                    }
                    let (rule, case) = (name.clone(), case.clone());
                    asked.push(Asked { rule, place, case, seen: refused && place == ITSELF, files });
                }
            }
        }
    }
    Ok(asked)
}

const ITSELF: &str = "as it is";
/// Where a case to refuse is put as well, and the item it is put in.
const WITHIN: [(&str, &str); 2] =
    [("in a `#[test] fn`", "#[test] fn asked()"), ("in a `#[cfg(test)] mod`", "#[cfg(test)] mod asked")];

/// `case` in each place where it is asked, with each of `UNDER` there.
fn places(case: &str, refused: bool) -> Vec<(&'static str, [String; 3])> {
    let mut places = vec![(ITSELF, UNDER.map(|(_, comment)| under_attributes(case, comment)))];
    if refused {
        places.extend(WITHIN.map(|(place, item)| {
            (place, UNDER.map(|(_, comment)| format!("{} {{\n{case}\n}}\n", under_attributes(item, comment))))
        }));
    } else if !code_only(case).contains("#[") {
        places.clear();
    }
    places
}

/// `case` with `comment` on a line of its own under each of its attributes.
fn under_attributes(case: &str, comment: &str) -> String {
    let code = code_only(case);
    let (mut out, mut from) = (String::new(), 0);
    for (at, _) in code.match_indices("#[") {
        let Some((close, _)) = arguments(code.as_bytes(), at + 1) else { continue };
        out.push_str(case.get(from..=close).unwrap_or_default());
        out.push('\n');
        out.push_str(comment);
        from = close + 1;
    }
    out.push_str(case.get(from..).unwrap_or_default());
    out
}

/// `rule`, a rule's whole text, with its own cases as the files it is for: those it names are of the repository.
fn of_its_cases(name: &str, rule: &str) -> String {
    let (mut own, mut left_out) = (String::new(), false);
    for line in rule.lines() {
        if !line.trim().is_empty() && !line.starts_with([' ', '#', '-']) {
            left_out = line.starts_with("files:") || line.starts_with("ignores:");
        }
        if !left_out {
            own.push_str(line);
            own.push('\n');
        }
    }
    format!("{own}files: [\"asked/{name}/**\"]\n")
}

/// The code of a case as the pack writes one in YAML: a block under `|`, or one line, in quotes or bare.
fn code(case: &str) -> Result<String> {
    let (first, rest) = case.split_once('\n').unwrap_or((case, ""));
    let first = first.trim_start().trim_start_matches("- ").trim();
    if matches!(first, "|" | "|-") {
        let indent = rest.lines().find(|line| !line.trim().is_empty()).map_or(0, indent);
        let lines = rest.lines().map(|line| line.get(indent..).unwrap_or_default());
        return Ok(lines.collect::<Vec<_>>().join("\n").trim_end().to_owned());
    }
    let quoted = |mark| first.strip_prefix(mark).and_then(|said| said.strip_suffix(mark));
    if !rest.trim().is_empty() || first.starts_with(['|', '>']) {
        return Err(
            format!("`{first}` is not read: write a case on one line, or as a block under `|`").into()
        );
    }
    match (quoted('\''), first.starts_with('"')) {
        (Some(said), _) => Ok(said.replace("''", "'")),
        (None, true) => Ok(serde_json::from_str(first)?),
        (None, false) => Ok(first.to_owned()),
    }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// What to say where a rule's answers differ, by how much it `found` in each file.
fn told(asked: &[Asked], found: &BTreeMap<String, usize>) -> Result {
    let (mut blind, mut wrong) = (Vec::new(), BTreeMap::<&str, Vec<String>>::new());
    for Asked { rule, place, case, seen, files } in asked {
        let [plain, commented @ ..] = files.each_ref().map(|file| found.get(file).copied().unwrap_or(0));
        if *seen && plain == 0 {
            blind.push(format!("{rule}: {case}"));
        }
        for ((under, _), with) in UNDER.iter().skip(1).zip(commented) {
            if with != plain {
                let said =
                    format!("  {place}, {with} found with {under} under the attribute and {plain} without");
                wrong.entry(rule).or_default().push(format!("{said}:\n    {}", case.replace('\n', "\n    ")));
            }
        }
    }
    if !blind.is_empty() {
        return Err(format!(
            "asked for a comment under an attribute, these rules found nothing in a case they refuse, so what they \
             say there means nothing:\n{}",
            blind.join("\n")
        )
        .into());
    }
    if wrong.is_empty() {
        return Ok(());
    }
    let names = wrong.keys().copied().collect::<Vec<_>>().join(", ");
    let shown = wrong.iter().filter_map(|(rule, said)| {
        let answers = said.len();
        said.first().map(|first| format!("{RULES}/{rule}.yml, {answers} such answers, as this one:\n{first}"))
    });
    Err(format!(
        "a comment between an attribute and its item changes what these rules of the pack say: {names}\n{}\nLet \
         `follows` pass over it, as `shared-temp-folder.yml` does: `stopBy: {{ not: {{ any: [{{ kind: attribute_item \
         }}, {{ kind: line_comment }}, {{ kind: block_comment }}] }} }}`",
        shown.collect::<Vec<_>>().join("\n")
    )
    .into())
}

#[cfg(test)]
#[path = "rule_pack_attributes_tests.rs"]
mod tests;
