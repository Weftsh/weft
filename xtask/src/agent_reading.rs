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
        if file.starts_with(".claude/agents/") && !text.lines().any(|line| line.starts_with("tools: ")) {
            problems.push(format!("{file}: no `tools:` line, so it starts with every tool there is"));
        }
    }
    problems
}

fn most(file: &str) -> Option<usize> {
    if file == "CLAUDE.md" {
        return Some(GUIDE);
    }
    if file.starts_with(".claude/agents/") {
        return Some(AGENT);
    }
    let number = file.strip_prefix("docs/decisions/")?.split('-').next()?.parse::<u32>().ok()?;
    (number >= DECISIONS_FROM).then_some(DECISION)
}

/// Each file or folder of this repository the guide sends its reader to that is not there.
fn leads_nowhere(guide: &str, there: impl Fn(&str) -> bool) -> Vec<String> {
    let folders = ["docs/", "tools/", "specs/", ".claude/", ".githooks", "skills/"];
    guide
        .split(|c: char| c.is_whitespace() || "`(),;|:".contains(c))
        .filter(|word| folders.iter().any(|folder| word.starts_with(folder)) && !word.contains(['<', '*']))
        .map(|word| word.trim_end_matches('.'))
        .filter(|path| !there(path))
        .map(|path| format!("CLAUDE.md sends its reader to {path}, which is not there"))
        .collect()
}

#[cfg(test)]
#[path = "agent_reading_tests.rs"]
mod tests;
