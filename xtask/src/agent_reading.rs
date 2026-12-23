//! What every agent reads before it does anything stays small (decision 0240). `CLAUDE.md` had grown to 140,000 bytes, each
//! line of it worth keeping and none worth reading on every call of every agent, and was read some ten thousand times a day.

use std::path::Path;

/// The most `CLAUDE.md` may hold, some 2,500 tokens: what goes over it belongs in `docs/working/`, a line of it here.
const GUIDE: usize = 10_000;
/// The most a file in `.claude/agents/` may hold: a brief, sent with each of that agent's calls.
const AGENT: usize = 2_000;
/// The most a decision may hold, from the first one made under this rule.
const DECISION: usize = 4_000;
const DECISIONS_FROM: u32 = 240;

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files {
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
            problems.push(format!("{file}: {other} has this number too, so take the next free one"));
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
