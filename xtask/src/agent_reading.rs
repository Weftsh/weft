//! What every agent reads before it does anything stays small (decision 0240). `CLAUDE.md` had grown to 140,000 bytes, each
//! line of it worth keeping and none worth reading on every call of every agent, and was read some ten thousand times a day.

use std::path::Path;

/// The most `CLAUDE.md` may hold, some 2,500 tokens: what goes over it belongs in `docs/working/`, a line of it here.
const GUIDE: usize = 10_000;
/// The most a file in `.claude/agents/` may hold: a brief, sent with each of that agent's calls.
const AGENT: usize = 2_000;
/// A file in `.claude/skills/` has fewer lines than this: a skill leads to the scripts and repeats none.
const SKILL_LINES: usize = 60;
/// The most a decision may hold, from the first one made under this rule.
const DECISION: usize = 4_000;
const DECISIONS_FROM: u32 = 240;
/// The flows run by hand: an index, and beside it a file for each, so that whoever runs one opens that one alone.
const FLOWS: &str = "docs/e2e.md";
const FLOWS_FOLDER: &str = "docs/e2e/";
/// The most the index or a flow's file may hold: together they were one file of 649,363 bytes (issue 276).
const FLOW: usize = 30_000;

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files {
        if file.starts_with(".claude/skills/") {
            problems.extend(skill(root, file));
        }
        let Some(most) = most(file) else { continue };
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        if text.len() > most {
            problems.push(format!(
                "{file}: {} bytes, over the {most} it may hold: agents read it again and again (decision 0240)",
                text.len()
            ));
        }
        if file == "CLAUDE.md" {
            problems.extend(leads_nowhere(&text, |path| root.join(path).exists()));
        }
        if file.starts_with(".claude/agents/") && !names_its_tools(&text) {
            problems.push(format!("{file}: no `tools:` line, so it starts with every tool there is"));
        }
    }
    problems.extend(share_a_number(files));
    problems.extend(flows(root, files));
    problems
}

/// Whether a file is the index of the flows, or one of them.
pub(crate) fn is_a_flow(file: &str) -> bool {
    file == FLOWS || file.starts_with(FLOWS_FOLDER)
}

/// What keeps a reader from the flow they look for: a link to nothing, a file the index does not name, and a flow written
/// into the index, as a branch from before the flows had their own files brings back.
fn flows(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut listed = std::collections::BTreeSet::new();
    for file in files.iter().filter(|file| is_a_flow(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        let folder = if file == FLOWS { "docs/" } else { FLOWS_FOLDER };
        for link in links(&text) {
            let path = format!("{folder}{}", link.trim_start_matches("./"));
            if !root.join(&path).exists() {
                problems.push(format!("{file} links to {link}, which is not there"));
            }
            if file == FLOWS {
                listed.insert(path);
            }
        }
        if file == FLOWS {
            problems.extend((1..).zip(text.lines()).filter(|(_, line)| holds_a_flow(line)).map(|(at, _)| {
                format!("{file}:{at}: a flow is written here: it goes in its own file in {FLOWS_FOLDER}, linked from here")
            }));
        }
    }
    let unlisted = files.iter().filter(|file| file.starts_with(FLOWS_FOLDER) && !listed.contains(*file));
    problems.extend(unlisted.map(|file| format!("{file}: {FLOWS} has no link to it, so nobody finds it")));
    problems
}

/// Where the links of a Markdown file lead within this repository, code left out.
fn links(text: &str) -> Vec<String> {
    let (mut fenced, mut links) = (false, Vec::new());
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced {
            let prose: String = line.split('`').step_by(2).collect();
            let targets = prose.split("](").skip(1).filter_map(|rest| rest.split([')', '#']).next());
            links.extend(targets.filter(|to| !to.is_empty() && !to.contains(':')).map(str::to_owned));
        }
    }
    links
}

/// Whether a line starts a flow's section (`### 47. A title`, `### 4–6. A title`) or is its row in a table (`| 47 | ...`).
fn holds_a_flow(line: &str) -> bool {
    let numbered = |rest: &str, end: &[char]| {
        let after = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        after.len() < rest.len() && after.trim_start().starts_with(end)
    };
    line.strip_prefix("### ").is_some_and(|rest| numbered(rest, &['.', '–', '-']))
        || line.strip_prefix('|').is_some_and(|rest| numbered(rest.trim_start(), &['|']))
}

/// What is wrong with a file of a skill: its length, and each script it names that is not there.
fn skill(root: &Path, file: &str) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(root.join(file)) else { return Vec::new() };
    let mut problems = Vec::new();
    let lines = text.lines().count();
    if lines >= SKILL_LINES {
        problems.push(format!(
            "{file}: {lines} lines, and a skill has under {SKILL_LINES}: lead to what says the rest (decision 0240)"
        ));
    }
    let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || "._-/".contains(c)));
    let paths = words.map(|word| word.trim_start_matches("./").trim_end_matches('.'));
    let named: std::collections::BTreeSet<&str> = paths.filter(|path| path.starts_with("tools/")).collect();
    let gone = named.into_iter().filter(|path| !root.join(path).exists());
    problems.extend(gone.map(|path| format!("{file} names {path}, which is not there")));
    problems
}

/// Decisions with one number: two pull requests that each took the next one merge without a conflict, and what
/// cites that number then means either.
fn share_a_number(files: &[String]) -> Vec<String> {
    let mut first = std::collections::BTreeMap::new();
    let mut problems = Vec::new();
    for file in files {
        let Some(number) = decision(file) else { continue };
        if let Some(other) = first.insert(number, file) {
            problems.push(format!(
                "{file}: {other} has this number too: \"Decisions\" in CONTRIBUTING.md says which it takes"
            ));
        }
    }
    problems
}

/// The number of a decision, from its file's name.
fn decision(file: &str) -> Option<u32> {
    file.strip_prefix("docs/decisions/")?.split('-').next()?.parse().ok()
}

fn most(file: &str) -> Option<usize> {
    if file == "CLAUDE.md" {
        return Some(GUIDE);
    }
    if file.starts_with(".claude/agents/") {
        return Some(AGENT);
    }
    if is_a_flow(file) {
        return Some(FLOW);
    }
    (decision(file)? >= DECISIONS_FROM).then_some(DECISION)
}

/// Whether an agent's settings, between its first two `---`, say which tools it has.
fn names_its_tools(agent: &str) -> bool {
    let mut lines = agent.lines();
    lines.next() == Some("---")
        && lines.take_while(|line| *line != "---").any(|line| line.starts_with("tools: "))
}

/// Each file or folder of this repository the guide sends its reader to that is not there, and each it would have read
/// whole beside it (`@docs/guide.md`), past the most it may hold.
fn leads_nowhere(guide: &str, there: impl Fn(&str) -> bool) -> Vec<String> {
    let folders = [
        "bins/",
        "crates/",
        "docs/",
        "install/",
        "skills/",
        "specs/",
        "tools/",
        "web/",
        "xtask/",
        ".claude/",
        ".github/",
        ".githooks",
        ".semgrep/",
        ".unslop/",
    ];
    let leads = |word: &str| folders.iter().any(|folder| word.starts_with(folder)) || word.ends_with(".md");
    let words = guide.split(|c: char| c.is_whitespace() || "`'\"(),;|:".contains(c));
    let words = words.map(|word| word.trim_end_matches('.')).filter(|word| !word.contains(['<', '*']));
    let mut problems = Vec::new();
    for word in words {
        if word.strip_prefix('@').is_some_and(leads) {
            problems.push(format!(
                "CLAUDE.md has {word} read whole beside it: name the file, and when to read it"
            ));
        } else if leads(word) && !there(word) {
            problems.push(format!("CLAUDE.md sends its reader to {word}, which is not there"));
        }
    }
    problems
}

#[cfg(test)]
#[path = "agent_reading_tests.rs"]
mod tests;
