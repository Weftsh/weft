//! Weft's Rust rule pack (`.unslop/`, decision 0130): clippy's settings, and ast-grep's rules over the syntax tree for
//! what a lint over one expression cannot see, such as a value named as a secret in a log line, or a lock taken in an
//! `if let`'s condition and again in its block. Each rule is tested against its cases, then every Rust, TypeScript,
//! JavaScript and Python file is read, with the rules of its own language: seconds for the whole tree, so it runs with
//! the static checks, before each commit and in every run. What a macro is given is read as well
//! (`rule_pack_macros.rs`), so no rule needs a branch of its own for `assert!(..)`. A rule's cases are tested in other
//! everyday spellings too (`rule_pack_spellings.rs`) and with a comment under an attribute (`rule_pack_attributes.rs`),
//! and a rule that finds something by its place (`nthChild`) counts that place without the comments. A file a rule
//! leaves out under an issue (`# #1390` in its `ignores`) is read as well: once the rule finds nothing in it, it has to
//! come off that list. That these looks still find what they were written for is tried too (`rule_pack_past.rs`).

use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Output};

use crate::Result;
use crate::gates::{self, Mode};
use crate::scan;

#[path = "rule_pack_attributes.rs"]
mod attributes;
#[path = "rule_pack_macros.rs"]
mod macros;
use macros::Opened;
#[path = "rule_pack_names.rs"]
mod names;
#[path = "rule_pack_past.rs"]
mod past;
#[path = "rule_pack_spellings.rs"]
mod spellings;
#[path = "rule_pack_yaml.rs"]
mod yaml;
use yaml::{Held, Node};

/// The one package CI installs ast-grep with, at the release the rules are written for.
const REQUIREMENTS: &str = ".unslop/requirements.txt";
/// Where CI installs it, under its home: the folder its cache saves and restores.
const VENV: &str = ".cache/weft-ast-grep";
/// The pack: what the look inside macros has to have beside the files it reads.
const PACK: &str = ".unslop/";
/// ast-grep's project: where its rules and their cases are.
const CONFIG: &str = ".unslop/sgconfig.yml";
/// Its rules, one file each, and each rule's cases, `<rule>-test.yml`, as `sgconfig.yml` names them.
const RULES: &str = ".unslop/ast-grep/rules";
const CASES: &str = ".unslop/ast-grep/tests";

/// Tests the rules against their cases, then reads every file in a language that has any: what a rule finds fails the gate.
pub(crate) fn check(root: &Path, mode: Mode) -> Result {
    names::check(root)?;
    let bare = untested(&stems(&root.join(RULES))?, &stems(&root.join(CASES))?);
    if !bare.is_empty() {
        return Err(format!(
            "every rule of the pack comes with its cases, and these have none in {CASES}: {}",
            bare.join(", ")
        )
        .into());
    }
    places(root)?;
    let Some(program) = program(root, mode)? else { return Ok(()) };
    quiet(root, &program, &["test", "--config", CONFIG, "--skip-snapshot-tests"]).map_err(|failed| {
        format!("a rule of the pack missed one of its cases, or found a case it should pass: {failed}")
    })?;
    let rust = spellings::rust_rules(root)?;
    let (tree, macros, spellings, attributes, past) = std::thread::scope(|threads| {
        let macros = threads.spawn(|| in_macros(root, &program).map_err(|error| error.to_string()));
        let spellings =
            threads.spawn(|| spellings::check(&rust, &program).map_err(|error| error.to_string()));
        let attributes =
            threads.spawn(|| attributes::check(&rust, &program).map_err(|error| error.to_string()));
        let past = threads.spawn(|| past::check(&program).map_err(|error| error.to_string()));
        let scan = ["scan", "--config", CONFIG, "--error", "."];
        let tree = Command::new(&program).args(scan).current_dir(root).output();
        let macros = macros.join().unwrap_or_else(|_| Err("the look inside macros stopped short".to_owned()));
        let stopped = || Err("the look at the rules' cases written another way stopped short".to_owned());
        let spellings = spellings.join().unwrap_or_else(|_| stopped());
        let attributes = attributes.join().unwrap_or_else(|_| stopped());
        let past =
            past.join().unwrap_or_else(|_| Err("the look at the past mistakes stopped short".to_owned()));
        (tree, macros, spellings, attributes, past)
    });
    past?;
    spellings?;
    attributes?;
    let (tree, (macros, opened)) = (tree?, macros?);
    if !tree.status.success() {
        print!("{}", String::from_utf8_lossy(&tree.stdout));
        eprint!("{}", String::from_utf8_lossy(&tree.stderr));
    }
    if !macros.is_empty() {
        println!("In what a macro is given:\n{}", macros.join("\n"));
    }
    if !tree.status.success() || !macros.is_empty() {
        let how = "change it, or put `// ast-grep-ignore: <rule>` (in Python `# ast-grep-ignore: <rule>`) on the \
                   line before with why (decision 0130). What a macro is given takes no such line: where it is meant, \
                   give it a name with `let` before the macro, and put the line there";
        return Err(format!("a rule of the pack found the code above: {how}").into());
    }
    for rule in stems(&root.join(RULES))? {
        let text = std::fs::read_to_string(root.join(RULES).join(format!("{rule}.yml")))?;
        let mended = mended(&text, |whole, files| found_in_either(root, &opened, &program, whole, files))
            .map_err(|error| format!("{RULES}/{rule}.yml: {error}"))?;
        if !mended.is_empty() {
            return Err(format!(
                "{RULES}/{rule}.yml leaves out files under an issue, and finds nothing in these any more: take them \
                 off its `ignores`, so that it holds them too: {}",
                mended.join(", ")
            )
            .into());
        }
    }
    Ok(())
}

/// The files `rule` leaves out under an issue in which it finds nothing: they are mended, or gone. `found` says in
/// which of the files it is given the rule it is given finds something.
fn mended(rule: &str, found: impl Fn(&str, &[String]) -> Result<Vec<String>>) -> Result<Vec<String>> {
    let (whole, mut listed) = without_listed(rule)?;
    if !listed.is_empty() {
        let left = found(&whole, &listed)?;
        listed.retain(|file| !left.contains(file));
    }
    Ok(listed)
}

/// `rule` without the entries of its `ignores` that stand under an issue, and those entries. A comment above one
/// (`# #1390`) is of every entry up to the next comment above one, but for a lone `#`, which says nothing; and a comment
/// at the end of a line of the entries that begin on that line. Each is put as `""`, which leaves no file out, so that
/// the rest stays as it is written. ast-grep takes `glob: <path>` for an entry too: under an issue that is refused, as no
/// file could be named from it.
fn without_listed(rule: &str) -> Result<(String, Vec<String>)> {
    let read = yaml::read(rule)?;
    let (mut whole, mut listed, mut from) = (String::new(), Vec::new(), 0);
    let ignores = read.at("ignores");
    let mut above = ignores.is_some_and(|list| list.above.iter().any(|words| names_an_issue(words)));
    for entry in ignores.and_then(Node::items).unwrap_or_default() {
        if entry.above.iter().any(|words| !words.trim().is_empty()) {
            above = entry.above.iter().any(|words| names_an_issue(words));
        }
        let beside = entry.beside.as_deref().is_some_and(names_an_issue);
        if !(above || beside) {
            continue;
        }
        let no_path = || format!("line {}: write an entry under an issue as a path", entry.line);
        listed.push(entry.text().ok_or_else(no_path)?.to_owned());
        let before = rule.get(from..entry.bytes.start);
        whole.push_str(before.ok_or_else(|| format!("line {}: an entry out of its place", entry.line))?);
        whole.push_str("\"\"");
        from = entry.bytes.end;
    }
    whole.push_str(rule.get(from..).unwrap_or_default());
    Ok((whole, listed))
}

/// Whether `words` hold an issue's number, as `#1390`.
fn names_an_issue(words: &str) -> bool {
    words.split('#').skip(1).any(|after| after.starts_with(|first: char| first.is_ascii_digit()))
}

/// What the pack's rules find in what the macros of the Rust files are given, and those files.
fn in_macros(root: &Path, program: &str) -> Result<(Vec<String>, Opened)> {
    let opened = Opened::of(root, &scan::repo_files(root)?, PACK)?;
    let output = Command::new(program)
        .args(["scan", "--config", CONFIG, "--json=stream", "."])
        .current_dir(opened.path())
        .output()?;
    looked(program, &output)?;
    Ok((opened.found(&String::from_utf8_lossy(&output.stdout))?, opened))
}

/// That a scan could look: 1 says that it found something of severity `error`, and anything above that it could not.
fn looked(program: &str, scan: &Output) -> Result {
    if matches!(scan.status.code(), Some(0 | 1)) {
        return Ok(());
    }
    eprint!("{}", String::from_utf8_lossy(&scan.stderr));
    Err(format!("`{program} scan` exited with {}", scan.status).into())
}

/// As `found`, in what the macros of those files are given too: a file whose only such line is an `assert!(..)` is not
/// mended.
fn found_in_either(
    root: &Path,
    opened: &Opened,
    program: &str,
    rule: &str,
    files: &[String],
) -> Result<Vec<String>> {
    let mut either = found(root, program, rule, files)?;
    let others: Vec<_> = files.iter().filter(|file| !either.contains(file)).cloned().collect();
    either.extend(found(opened.path(), program, rule, &others)?);
    Ok(either)
}

/// Those of `files` in which `rule`, a rule's whole text, finds something. One that is not there holds nothing.
fn found(root: &Path, program: &str, rule: &str, files: &[String]) -> Result<Vec<String>> {
    let there: Vec<_> = files.iter().filter(|file| root.join(file).is_file()).collect();
    if there.is_empty() {
        return Ok(Vec::new());
    }
    let output = Command::new(program)
        .args(["scan", "--inline-rules", rule, "--json=stream"])
        .args(there)
        .current_dir(root)
        .output()?;
    looked(program, &output)?;
    files_of(&String::from_utf8_lossy(&output.stdout))
}

/// The file of each thing found, from what `ast-grep scan --json=stream` prints: one on each line.
fn files_of(stream: &str) -> Result<Vec<String>> {
    let file = |line: &str| -> Result<String> {
        let hit: serde_json::Value = serde_json::from_str(line)?;
        let file = hit.get("file").and_then(serde_json::Value::as_str);
        Ok(file.ok_or("ast-grep found something and names no file")?.to_owned())
    };
    stream.lines().filter(|line| !line.trim().is_empty()).map(file).collect()
}

/// ast-grep to run: in CI the release the pack pins, installed in the virtualenv CI caches when it is not there yet;
/// on a developer's machine the one on `PATH`, or none (a gate CI runs).
fn program(root: &Path, mode: Mode) -> Result<Option<String>> {
    let pinned = pinned(root)?;
    match mode {
        Mode::Ci => {
            let home = std::env::var("HOME").map_err(|_| "HOME is not set: CI keeps ast-grep under it")?;
            let venv = format!("{home}/{VENV}");
            let program = format!("{venv}/bin/ast-grep");
            if version(&program).as_deref() != Some(pinned.as_str()) {
                gates::run(root, "python3", &["-m", "venv", "--clear", &venv])?;
                let pip = format!("{venv}/bin/pip");
                gates::run(
                    root,
                    &pip,
                    &["install", "-q", "--disable-pip-version-check", "-r", REQUIREMENTS],
                )?;
            }
            Ok(Some(program))
        }
        Mode::Local => {
            let Some(found) = version("ast-grep") else {
                gates::missing("ast-grep (`pip install -r .unslop/requirements.txt` in a virtualenv)", mode)?;
                return Ok(None);
            };
            if found != pinned {
                eprintln!(
                    "  NOTE: ast-grep {found} is installed and the rules are written for {pinned} ({REQUIREMENTS}): \
                     what it finds may differ from CI"
                );
            }
            Ok(Some("ast-grep".to_owned()))
        }
    }
}

/// The release `.unslop/requirements.txt` pins. One that is not exact is refused: what CI installs would change by itself.
fn pinned(root: &Path) -> Result<String> {
    let text = std::fs::read_to_string(root.join(REQUIREMENTS))?;
    let release = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("ast-grep-cli=="))
        .ok_or_else(|| format!("{REQUIREMENTS} pins no `ast-grep-cli==<release>`"))?;
    let number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if !release.split('.').all(number) {
        return Err(format!(
            "{REQUIREMENTS} pins `ast-grep-cli=={release}`: write an exact release, numbers between dots, and nothing \
             after it"
        )
        .into());
    }
    Ok(release.to_owned())
}

/// The release of the ast-grep `program` names, if it runs: `ast-grep --version` says `ast-grep 0.51.3`.
fn version(program: &str) -> Option<String> {
    let output =
        Command::new(program).arg("--version").output().ok().filter(|output| output.status.success())?;
    String::from_utf8_lossy(&output.stdout).split_whitespace().nth(1).map(str::to_owned)
}

/// Runs `program`, showing what it said only when it fails.
fn quiet(root: &Path, program: &str, args: &[&str]) -> Result {
    let output = Command::new(program).args(args).current_dir(root).output()?;
    if output.status.success() {
        return Ok(());
    }
    print!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    Err(format!("`{program} {}` exited with {}", args.join(" "), output.status).into())
}

/// The rules, of `rules`, with no `<rule>-test` among `cases`.
fn untested(rules: &[String], cases: &[String]) -> Vec<String> {
    rules.iter().filter(|rule| !cases.contains(&format!("{rule}-test"))).cloned().collect()
}

/// Fails when a rule finds something by a place that counts the comments before it. It only reads the rules' text, so it
/// needs no ast-grep.
fn places(root: &Path) -> Result {
    let mut wrong = Vec::new();
    for rule in stems(&root.join(RULES))? {
        let file = format!("{RULES}/{rule}.yml");
        let counted = counts_comments(&std::fs::read_to_string(root.join(&file))?);
        for (line, write) in counted.map_err(|error| format!("{file}: {error}"))? {
            wrong.push(format!("  {file}:{line}: write `{write}`, with its own position"));
        }
    }
    if wrong.is_empty() {
        return Ok(());
    }
    Err(format!(
        "ast-grep counts a comment as a place, so one beside an argument hides a mistake from these rules or turns a \
         right line red. Leave the comments out:\n{}",
        wrong.join("\n")
    )
    .into())
}

/// The lines of `rule`, a rule's whole text, with an `nthChild` that counts comments, and what to write there in the
/// rule's language.
fn counts_comments(rule: &str) -> Result<Vec<(usize, String)>> {
    let rule = yaml::read(rule)?;
    let (kinds, not): (&[&str], _) = if is_rust(&rule) {
        (&["line_comment", "block_comment"], "{ any: [{ kind: line_comment }, { kind: block_comment }] }")
    } else {
        (&["comment"], "{ kind: comment }")
    };
    let mut lines = BTreeSet::new();
    counted(&rule, kinds, &mut lines);
    let write = format!("nthChild: {{ position: 1, ofRule: {{ not: {not} }} }}");
    Ok(lines.into_iter().map(|line| (line, write.clone())).collect())
}

/// Adds the line of each `nthChild` within `node` that does not leave out `kinds`: once, however many aliases name it.
fn counted(node: &Node, kinds: &[&str], lines: &mut BTreeSet<usize>) {
    match &node.held {
        Held::Mapping(pairs) => {
            for (key, value) in pairs {
                if key.text() == Some("nthChild") && !leaves_out(value, kinds) {
                    lines.insert(key.line);
                }
                counted(key, kinds, lines);
                counted(value, kinds, lines);
            }
        }
        Held::List(items) => items.iter().for_each(|item| counted(item, kinds, lines)),
        Held::Text(_) => {}
    }
}

/// Whether `rule`, a rule's whole text, is for Rust.
fn for_rust(rule: &str) -> Result<bool> {
    Ok(is_rust(&yaml::read(rule)?))
}

/// Whether `rule` is for Rust, by any name ast-grep takes for it.
fn is_rust(rule: &Node) -> bool {
    let language = rule.at("language").and_then(Node::text).unwrap_or_default();
    ["rust", "rs"].iter().any(|name| language.eq_ignore_ascii_case(name))
}

/// Whether `place`, what an `nthChild` holds, has an `ofRule` whose `not` is each of `kinds` and asks no more of it.
fn leaves_out(place: &Node, kinds: &[&str]) -> bool {
    let Some(not) = place.at("ofRule").and_then(|of| of.at("not")) else { return false };
    let any = not.only("any").and_then(Node::items);
    let left_out = any.unwrap_or(std::slice::from_ref(not));
    kinds.iter().all(|kind| left_out.iter().any(|one| one.only("kind").and_then(Node::text) == Some(*kind)))
}

/// The names of the YAML files in `dir`, without `.yml`, sorted.
fn stems(dir: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".yml") {
            names.push(stem.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

#[cfg(test)]
#[path = "rule_pack_tests.rs"]
mod tests;
