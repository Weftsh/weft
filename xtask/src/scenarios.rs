//! The scenarios a change adds or edits, one a line, so that they can be run without the rest of their file, and after
//! them some that use a step it changes (`scenario_steps.rs`).
//!
//! A scenario is compared with those its file had before, by all that decides how it runs: its own lines, its
//! `Background`s and the tags above it. So one that only moved down its file is not named, nor one whose neighbour
//! changed, which the line numbers of a diff cannot always tell.

use std::path::Path;
use std::process::Command;

use crate::Result;
use crate::affected::changed_files;
use crate::scenario_steps;

const FEATURES: &str = "specs/features/";
/// Where the tags stand whose scenarios a script carries out.
const SCRIPTED: &str = "crates/features/src/scripted.rs";

/// A scenario, or one row of an outline's `Examples`.
#[derive(Debug)]
pub(crate) struct Scenario {
    /// The line of `Scenario:`, or of the row.
    line: usize,
    name: String,
    /// Its own and those of what it stands in, without the `@`.
    tags: Vec<String>,
    /// All that decides how it runs.
    is: Vec<String>,
    /// Those of its `Background`s first.
    pub(crate) steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    /// `given`, `when` or `then`: an `And` is what the step before it is.
    pub(crate) kind: &'static str,
    pub(crate) text: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Since {
    /// Those `weft-features` or the dashboard's tests run, and then what steps add to them.
    run: Vec<String>,
    /// The others, each with what does run it.
    elsewhere: Vec<String>,
    /// What is not run for the steps it changes.
    unrun: Vec<String>,
}

pub(crate) fn run(root: &Path, base: &str) -> Result {
    let since = since(root, base)?;
    for named in &since.elsewhere {
        eprintln!("left out: {named}");
    }
    for said in &since.unrun {
        eprintln!("{said}");
    }
    if since.run.is_empty() {
        eprintln!(
            "no scenario that weft-features or the dashboard's tests run was added or edited since {base}, or uses a \
             step that was"
        );
    }
    for named in &since.run {
        println!("{named}");
    }
    Ok(())
}

fn since(root: &Path, base: &str) -> Result<Since> {
    // Where the change began, so that what `main` got since is not named as the change's. A clone too shallow to say
    // compares with the base itself.
    let began = git(root, &["merge-base", base, "HEAD"])?;
    let began = began.as_deref().map_or(base, str::trim);
    let Some(files) = changed_files(root, began)? else {
        return Err(
            format!("{base} is not a commit this clone has: `git fetch` it, or give another --base").into()
        );
    };
    let scripts = scripts(root)?;
    let mut since = Since::default();
    for file in files.iter().filter(|file| is_feature(file)) {
        let path = root.join(file);
        if !path.exists() {
            continue;
        }
        let before = git(root, &["show", &format!("{began}:{file}")])?.unwrap_or_default();
        let after = std::fs::read_to_string(path).map_err(|why| format!("{file}: {why}"))?;
        for scenario in touched(&before, &after) {
            let named = scenario.named(file);
            match elsewhere(file, &scenario.tags, &scripts) {
                Some(how) => since.elsewhere.push(format!("{named}: {how}")),
                None => since.run.push(named),
            }
        }
    }
    let steps = scenario_steps::since(root, began, &files, &since.run)?;
    since.run.extend(steps.run);
    since.unrun = steps.unrun;
    Ok(since)
}

impl Scenario {
    fn named(&self, file: &str) -> String {
        format!("{file}:{} {}", self.line, self.name)
    }
}

/// Every scenario that `weft-features` or the dashboard's tests run, as it is named, by file and line.
pub(crate) fn all_run(root: &Path) -> Result<Vec<(String, Scenario)>> {
    let scripts = scripts(root)?;
    let mut all = Vec::new();
    let mut files = crate::scan::repo_files(root)?;
    files.retain(|file| is_feature(file) && root.join(file).exists());
    files.sort();
    for file in files {
        let text = std::fs::read_to_string(root.join(&file)).map_err(|why| format!("{file}: {why}"))?;
        let mut scenarios = read(&text);
        scenarios.retain(|scenario| elsewhere(&file, &scenario.tags, &scripts).is_none());
        all.extend(scenarios.into_iter().map(|scenario| (scenario.named(&file), scenario)));
    }
    Ok(all)
}

/// What git prints, or nothing when it has no such commit or file.
pub(crate) fn git(root: &Path, args: &[&str]) -> Result<Option<String>> {
    let output = Command::new("git").args(args).current_dir(root).output()?;
    Ok(output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned()))
}

fn is_feature(file: &str) -> bool {
    file.starts_with(FEATURES) && file.ends_with(".feature")
}

/// The scenarios of `after` that `before` does not have just so.
fn touched(before: &str, after: &str) -> Vec<Scenario> {
    let mut before: Vec<Vec<String>> = read(before).into_iter().map(|scenario| scenario.is).collect();
    let mut after = read(after);
    after.retain(|scenario| match before.iter().position(|is| *is == scenario.is) {
        Some(same) => {
            before.swap_remove(same);
            false
        }
        None => true,
    });
    after
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Feature,
    Rule,
    Background,
    Scenario,
    Examples,
}

const KEYWORDS: [(&str, Kind); 9] = [
    ("Feature:", Kind::Feature),
    ("Rule:", Kind::Rule),
    ("Background:", Kind::Background),
    ("Scenario:", Kind::Scenario),
    ("Example:", Kind::Scenario),
    ("Scenario Outline:", Kind::Scenario),
    ("Scenario Template:", Kind::Scenario),
    ("Examples:", Kind::Examples),
    ("Scenarios:", Kind::Examples),
];

/// A keyword's line with all up to the next one's, from the first tag or comment above it.
#[derive(Debug)]
struct Part<'a> {
    kind: Kind,
    line: usize,
    name: &'a str,
    tags: Vec<String>,
    /// Without the rows of `Examples` below their header, which stand in `rows`, each with its line.
    lines: Vec<&'a str>,
    header: Option<&'a str>,
    rows: Vec<(usize, &'a str)>,
    steps: Vec<Step>,
}

impl Part<'_> {
    /// Its lines without the empty ones at its end, which come and go with what is below it.
    fn text(&self) -> String {
        self.lines.join("\n").trim_end().to_owned()
    }
}

fn parts(text: &str) -> Vec<Part<'_>> {
    let mut parts: Vec<Part<'_>> = Vec::new();
    // The tags and comments met since the last line that is neither: they are the next keyword's, if one follows.
    let mut above: Vec<&str> = Vec::new();
    let mut quotes: Option<&str> = None;
    for (line, raw) in (1..).zip(text.lines()) {
        let said = raw.trim();
        let quote = ["\"\"\"", "```"].into_iter().find(|quote| said.starts_with(quote));
        if quotes.is_none() && (said.starts_with(['@', '#']) || said.is_empty() && !above.is_empty()) {
            above.push(raw);
            continue;
        }
        let keyword = KEYWORDS.iter().find_map(|(word, kind)| Some((*kind, said.strip_prefix(word)?.trim())));
        if let (None, Some((kind, name))) = (quotes, keyword) {
            let tags = above.iter().map(|line| line.trim()).filter(|line| line.starts_with('@'));
            let tags = tags.flat_map(|line| line.split_whitespace().map_while(|tag| tag.strip_prefix('@')));
            let tags = tags.map(str::to_owned).collect();
            let mut lines = std::mem::take(&mut above);
            lines.push(raw);
            parts.push(Part {
                kind,
                line,
                name,
                tags,
                lines,
                header: None,
                rows: Vec::new(),
                steps: Vec::new(),
            });
            continue;
        }
        let Some(part) = parts.last_mut() else { continue };
        part.lines.append(&mut above);
        if quotes.is_none() && matches!(part.kind, Kind::Background | Kind::Scenario) {
            let before = part.steps.last().map_or("given", |step| step.kind);
            part.steps.extend(step(said, before));
        }
        match quotes {
            Some(open) if said.starts_with(open) => quotes = None,
            Some(_) => {}
            // A text may end on the line it began on.
            None => quotes = quote.filter(|quote| said.matches(quote).count() == 1),
        }
        let a_row = part.kind == Kind::Examples && said.starts_with('|');
        if a_row && part.header.is_some() {
            part.rows.push((line, raw));
        } else {
            part.header = part.header.or(a_row.then_some(raw));
            part.lines.push(raw);
        }
    }
    if let Some(last) = parts.last_mut() {
        last.lines.append(&mut above);
    }
    parts
}

/// The step that the line `said` is, if it is one.
fn step(said: &str, before: &'static str) -> Option<Step> {
    let words = [
        ("Given ", "given"),
        ("When ", "when"),
        ("Then ", "then"),
        ("And ", before),
        ("But ", before),
        ("* ", before),
    ];
    let (kind, text) = words.iter().find_map(|(word, kind)| Some((*kind, said.strip_prefix(word)?)))?;
    Some(Step { kind, text: text.trim().to_owned() })
}

/// What a scenario has from the feature or the rule it stands in.
#[derive(Debug, Clone, Default)]
struct Around {
    tags: Vec<String>,
    background: String,
    steps: Vec<Step>,
}

fn read(text: &str) -> Vec<Scenario> {
    let (mut feature, mut rule) = (Around::default(), None::<Around>);
    let mut scenarios = Vec::new();
    let mut parts = parts(text).into_iter().peekable();
    while let Some(part) = parts.next() {
        match part.kind {
            Kind::Feature => feature.tags = part.tags,
            Kind::Rule => rule = Some(Around { tags: part.tags, ..Around::default() }),
            Kind::Background => {
                let around = rule.as_mut().unwrap_or(&mut feature);
                (around.background, around.steps) = (part.text(), part.steps);
            }
            Kind::Examples => {}
            Kind::Scenario => {
                let mut examples = Vec::new();
                while let Some(table) = parts.next_if(|next| next.kind == Kind::Examples) {
                    examples.push(table);
                }
                scenarios.extend(expand(&part, &examples, &[&feature, &rule.clone().unwrap_or_default()]));
            }
        }
    }
    scenarios
}

/// The scenario itself, or one for each row of its `Examples`, named as cucumber names it.
fn expand(part: &Part<'_>, examples: &[Part<'_>], around: &[&Around]) -> Vec<Scenario> {
    let mut is: Vec<String> =
        around.iter().flat_map(|around| [around.tags.join(" "), around.background.clone()]).collect();
    is.push(part.text());
    is.extend(examples.iter().map(Part::text));
    let tags: Vec<String> =
        around.iter().flat_map(|around| &around.tags).chain(&part.tags).cloned().collect();
    let steps = |filled: &dyn Fn(&str) -> String| {
        let own = part.steps.iter().map(|step| Step { kind: step.kind, text: filled(&step.text) });
        around.iter().flat_map(|around| around.steps.clone()).chain(own).collect()
    };
    if examples.is_empty() {
        let steps = steps(&str::to_owned);
        return vec![Scenario { line: part.line, name: part.name.to_owned(), tags, is, steps }];
    }
    let mut scenarios = Vec::new();
    for (at, table) in examples.iter().enumerate() {
        let header = cells(table.header.unwrap_or_default());
        for (line, row) in &table.rows {
            let cells = cells(row);
            let filled = |text: &str| {
                header
                    .iter()
                    .zip(&cells)
                    .fold(text.to_owned(), |text, (column, cell)| text.replace(&format!("<{column}>"), cell))
            };
            let tags = tags.iter().chain(&table.tags).cloned().collect();
            let is = is.iter().cloned().chain([at.to_string(), (*row).to_owned()]).collect();
            scenarios.push(Scenario {
                line: *line,
                name: filled(part.name),
                tags,
                is,
                steps: steps(&filled),
            });
        }
    }
    scenarios
}

/// The cells of a table's row; `\|` is a bar inside one.
fn cells(row: &str) -> Vec<String> {
    let row = row.trim().replace("\\|", "\0");
    let row = row.strip_prefix('|').unwrap_or(&row);
    let row = row.strip_suffix('|').unwrap_or(row);
    row.split('|').map(|cell| cell.trim().replace('\0', "|")).collect()
}

/// Each tag whose scenarios a script carries out, with the script, as `weft-features` lists them.
fn scripts(root: &Path) -> Result<Vec<(String, String)>> {
    let listed = std::fs::read_to_string(root.join(SCRIPTED))?;
    listed_scripts(&listed).ok_or_else(|| {
        format!(
            "{SCRIPTED} no longer lists its tags as `[(&str, &str); N] = [(\"tag\", \"script\"), ...];`, or not N \
             of them: read it in xtask/src/scenarios.rs as it is now"
        )
        .into()
    })
}

/// The pairs of the first list of them in `listed`; nothing when they are not as many as it says it has, so that one
/// written in a way not read here is never left out unsaid.
fn listed_scripts(listed: &str) -> Option<Vec<(String, String)>> {
    let (count, list) = listed.split_once("[(&str, &str); ")?.1.split_once("] = [")?;
    // Every second piece between quotes is a text.
    let texts: Vec<&str> = list.split_once("];")?.0.split('"').skip(1).step_by(2).collect();
    let (pairs, rest) = texts.as_chunks::<2>();
    let pairs: Vec<_> = pairs.iter().map(|[tag, script]| ((*tag).to_owned(), (*script).to_owned())).collect();
    (rest.is_empty() && pairs.len() == count.parse::<usize>().ok()?).then_some(pairs)
}

/// What runs a scenario of `file` with these tags, where that is neither `weft-features` nor the dashboard's tests.
fn elsewhere(file: &str, tags: &[String], scripts: &[(String, String)]) -> Option<String> {
    if tags.iter().any(|tag| tag == "pending") {
        return Some("nothing runs it yet, it is @pending".to_owned());
    }
    if file.starts_with("specs/features/site/") {
        return Some("Playwright runs it in web/site".to_owned());
    }
    let (_, script) = scripts.iter().find(|(tag, _)| tags.contains(tag))?;
    Some(format!("{script} carries it out"))
}

#[cfg(test)]
#[path = "scenarios_tests.rs"]
mod tests;
