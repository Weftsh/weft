//! The test scripts of the packages under `web/` that the gates run, and the files each takes. The gates start them from
//! `Suite`, and `test_files.rs` reads from it what is run, so the two cannot name different ones.

use std::path::Path;

use serde_json::{Map, Value};

use crate::Result;
use crate::scan::strip_ts_comments;
use crate::web_graph::normal;

/// A script of a `package.json` under `web/` that runs tests, by the gate that starts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Suite {
    AppSdk,
    Dashboard,
    Guardrails,
    /// ESLint's own configuration is tested where it lints.
    Lint,
    Sdk,
    Site,
    Ui,
    /// The walk's tests that open a browser: Playwright is installed with the web packages alone.
    Walk,
}

impl Suite {
    pub(crate) const ALL: [Self; 8] = [
        Self::AppSdk,
        Self::Dashboard,
        Self::Guardrails,
        Self::Lint,
        Self::Sdk,
        Self::Site,
        Self::Ui,
        Self::Walk,
    ];

    /// The folder of its `package.json`, and the script's name.
    pub(crate) const fn at(self) -> (&'static str, &'static str) {
        match self {
            Self::AppSdk => ("web/app-sdk", "test"),
            Self::Dashboard => ("web/dashboard", "test"),
            Self::Guardrails => ("web/guardrails", "test"),
            Self::Lint => ("web", "lint"),
            Self::Sdk => ("web/sdk", "test"),
            Self::Site => ("web/site", "test"),
            Self::Ui => ("web/ui", "test"),
            Self::Walk => ("web", "test:walk"),
        }
    }

    /// Runs it, with `env` set.
    pub(crate) fn run(self, root: &Path, env: &[(&str, &str)]) -> Result {
        let (folder, script) = self.at();
        crate::site::pnpm(&root.join(folder), &["run", script], env)
    }

    /// The files it gives `node --test`.
    pub(crate) fn patterns(self, root: &Path) -> std::result::Result<Vec<Pattern>, String> {
        let (folder, script) = self.at();
        let manifest = format!("{folder}/package.json");
        let text = std::fs::read_to_string(root.join(&manifest))
            .map_err(|error| format!("{manifest} cannot be read: {error}"))?;
        let json: Value = serde_json::from_str(&text).map_err(|error| format!("{manifest}: {error}"))?;
        let scripts = json.get("scripts").and_then(Value::as_object);
        let Some(scripts) = scripts.filter(|scripts| scripts.contains_key(script)) else {
            return Err(format!("{manifest} has no script `{script}`, which the gates run"));
        };
        let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_default();
        let mut found = Vec::new();
        given(scripts, script, &mut Vec::new(), &read, folder, &mut found)?;
        Ok(found)
    }
}

/// Which files a test script takes, from the repository's root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pattern {
    pub(crate) text: String,
    /// Whether node reads it, and not `sh`, for which `**` is one folder deep.
    deep: bool,
}

impl Pattern {
    fn new(folder: &str, word: &str) -> Option<Self> {
        let bare = word.trim_matches(['"', '\'']);
        Some(Self { text: normal(&Path::new(folder).join(bare))?, deep: bare != word })
    }

    pub(crate) fn takes(&self, file: &str) -> bool {
        let pattern: Vec<&str> = self.text.split('/').collect();
        let file: Vec<&str> = file.split('/').collect();
        self.folders(&pattern, &file)
    }

    fn folders(&self, pattern: &[&str], file: &[&str]) -> bool {
        match (pattern.split_first(), file.split_first()) {
            (None, None) => true,
            (Some((&"**", pattern)), _) if self.deep => (0..=file.len())
                .any(|skipped| file.get(skipped..).is_some_and(|rest| self.folders(pattern, rest))),
            (Some((first, pattern)), Some((name, file))) => {
                name_matches(first, name) && self.folders(pattern, file)
            }
            _ => false,
        }
    }
}

/// Whether `name` is what `pattern` says, whose `*` is any letters.
fn name_matches(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((before, after)) => name.strip_prefix(before).is_some_and(|rest| {
            (0..=rest.len()).any(|at| rest.get(at..).is_some_and(|rest| name_matches(after, rest)))
        }),
    }
}

/// Adds to `found` what `script` gives `node --test`: itself, by a script it runs with `pnpm run`, or by a program of the
/// package's own that it starts (`web/dashboard/tests/shards.mjs`).
fn given(
    scripts: &Map<String, Value>,
    script: &str,
    seen: &mut Vec<String>,
    read: &dyn Fn(&str) -> String,
    folder: &str,
    found: &mut Vec<Pattern>,
) -> std::result::Result<(), String> {
    if seen.iter().any(|known| known == script) {
        return Ok(());
    }
    seen.push(script.to_owned());
    let text = match scripts.get(script) {
        None => return Ok(()),
        Some(Value::String(text)) => text,
        Some(_) => return Err(format!("{folder}/package.json: its script `{script}` is no text")),
    };
    for command in text.split(['&', '|', ';']) {
        let words: Vec<&str> = command.split_whitespace().skip_while(|word| word.contains('=')).collect();
        match words.as_slice() {
            ["pnpm", "run", other, ..] => given(scripts, other, seen, read, folder, found)?,
            ["node", args @ ..] if args.contains(&"--test") => {
                let files = args.iter().filter(|arg| !arg.starts_with('-'));
                found.extend(files.filter_map(|file| Pattern::new(folder, file)));
            }
            ["node", program, ..] => {
                let Some(program) = normal(&Path::new(folder).join(program)) else { continue };
                found.extend(started(&read(&program)).iter().filter_map(|word| Pattern::new(folder, word)));
            }
            _ => {}
        }
    }
    Ok(())
}

/// What a program in JavaScript hands `node`, each still in its quotes: the strings right after a `"--test"`.
fn started(program: &str) -> Vec<String> {
    let code = strip_ts_comments(program);
    let after = code.split("\"--test\"").skip(1);
    after
        .flat_map(|rest| {
            rest.split(']')
                .next()
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|word| word.starts_with('"'))
        })
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
#[path = "web_suites_tests.rs"]
mod tests;
