//! Static gate: a link from one of the repository's Markdown files to another, or to a section of one, leads somewhere.
//! Three in `docs/working/known-fixes.md` were written as seen from the root and led nowhere (#2038). Pictures are held to
//! it as links are, and a target that begins with `/` is read from the root, as GitHub does.
//!
//! Links written as `[words][name]`, with `[name]: target` below, are refused, not read: the line with the target is what
//! is refused, as without one GitHub shows no link.
//!
//! Not seen: `<a href>` and `<img src>`, a `#L10` in a file that is not Markdown, and an indented block of code, which is
//! read as words. Nothing is asked of the network.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use regex_lite::Regex;

/// Stands for a character that Markdown does not read as its own: one between backticks, or behind a backslash.
const PLAIN: char = '\u{1}';
/// Stands for an underscore of a heading's words, where another may only slant them.
const UNDERSCORE: char = '\u{2}';

/// What follows a link's words: the target, in `<>` or not, and a title.
const TARGET: &str =
    r#"^\]\(\s*(?:<([^<>\n]*)>|((?:[^\s()]|\([^\s()]*\))*))(?:\s+(?:"[^"]*"|'[^']*'|\([^()]*\)))?\s*\)"#;
/// `[name]: target`, but not a footnote's `[^1]:`.
const DEFINED_BELOW: &str =
    r#"(?m)^[ \t>]*(?:[-*+] )?\[[^\s\[\]^][^\[\]]*\]:[\s>]*([^\s>]\S*)[ \t]*(?:$|["'(].*$)"#;

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let (Ok(target), Ok(defined_below), Some(headings)) =
        (Regex::new(TARGET), Regex::new(DEFINED_BELOW), Headings::new())
    else {
        return vec!["xtask/src/doc_links.rs: an expression of its own does not read".to_owned()];
    };
    let mut tree = Tree::of(root, files, headings);
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| file.ends_with(".md")) {
        let text = match std::fs::read_to_string(root.join(file)) {
            Ok(text) => text,
            // Deleted, and git not told yet.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                problems.push(format!("{file}: its links cannot be read: {error}"));
                continue;
            }
        };
        // Most files have no link at all.
        if !text.contains("](") && !text.contains("]:") {
            continue;
        }
        for part in parts(&text) {
            let words = spelled(&part.text, |c| if "[]()`".contains(c) { Some(PLAIN) } else { Some(c) });
            let line = |at: usize| part.line + words.get(..at).unwrap_or_default().matches('\n').count();
            for (at, _) in words.match_indices("](") {
                let found = target.captures(words.get(at..).unwrap_or_default());
                let wrong = match found.and_then(|found| found.get(1).or(found.get(2))) {
                    Some(to) => tree
                        .leads_nowhere(file, to.as_str())
                        .map(|why| format!("the link `{}` leads nowhere: {why}", to.as_str())),
                    None => Some(
                        "GitHub reads no link at this `](`: write a space in a target as `%20`, and what is no link \
                         between backticks"
                            .to_owned(),
                    ),
                };
                problems.extend(wrong.map(|why| format!("{file}:{}: {why}", line(at))));
            }
            for to in defined_below.captures_iter(&words).filter_map(|found| found.get(1)) {
                problems.push(format!(
                    "{file}:{}: `{}` is the target of a link written as `[words][name]`: write `[words](target)`",
                    line(to.start()),
                    to.as_str()
                ));
            }
        }
    }
    problems
}

/// What a link can lead to.
struct Tree<'a> {
    root: &'a Path,
    files: BTreeSet<&'a str>,
    folders: BTreeSet<&'a str>,
    headings: Headings,
    /// The names of the sections of each file a link asked for.
    sections: BTreeMap<String, BTreeSet<String>>,
}

impl<'a> Tree<'a> {
    fn of(root: &'a Path, files: &'a [String], headings: Headings) -> Self {
        let mut folders = BTreeSet::from([""]);
        for file in files {
            let mut path = file.as_str();
            while let Some((folder, _)) = path.rsplit_once('/') {
                if !folders.insert(folder) {
                    break;
                }
                path = folder;
            }
        }
        let files = files.iter().map(String::as_str).collect();
        Self { root, files, folders, headings, sections: BTreeMap::new() }
    }

    /// Why `target`, in `file`, leads nowhere. None when it leads somewhere, or out to the network.
    fn leads_nowhere(&mut self, file: &str, target: &str) -> Option<String> {
        let low = target.to_ascii_lowercase();
        if ["http:", "https:", "mailto:"].iter().any(|scheme| low.starts_with(scheme)) {
            return None;
        }
        if target.is_empty() {
            return Some("it names nothing".to_owned());
        }
        let (path, section) = target.split_once('#').unwrap_or((target, ""));
        let mut to = if path.is_empty() {
            file.to_owned()
        } else {
            match from(file, &decoded(path)) {
                Some(to) => to,
                None => return Some("it goes up out of the repository".to_owned()),
            }
        };
        let is_folder = self.folders.contains(to.as_str());
        if !(is_folder || self.files.contains(to.as_str())) || !self.root.join(&to).exists() {
            return Some(format!("git has no {to} (a link is read from the folder of its own file)"));
        }
        if is_folder {
            // GitHub shows it below what the folder holds.
            to = format!("{to}/README.md").trim_start_matches('/').to_owned();
        }
        if section.is_empty() || !to.ends_with(".md") {
            return None;
        }
        let section = decoded(section);
        if !self.sections.contains_key(&to) {
            let text = std::fs::read_to_string(self.root.join(&to)).unwrap_or_default();
            self.sections.insert(to.clone(), self.headings.sections(&text));
        }
        let known = self.sections.get(&to).is_some_and(|sections| sections.contains(&section));
        (!known).then(|| format!("no heading of {to} makes the section `{section}`"))
    }
}

/// The path from the repository's root that `path` is in `file`. None when it goes up out of that.
fn from(file: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = file.split('/').collect();
    parts.pop();
    if path.starts_with('/') {
        parts.clear();
    }
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()?),
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// `text` with each `%20` and its like as what it stands for.
fn decoded(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let code = after.get(..2).filter(|_| *first == b'%').and_then(|code| std::str::from_utf8(code).ok());
        let byte = code.and_then(|code| u8::from_str_radix(code, 16).ok());
        bytes.push(byte.unwrap_or(*first));
        rest = if byte.is_some() { after.get(2..).unwrap_or_default() } else { after };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// How GitHub names a file's sections by its headings.
struct Headings {
    picture: Regex,
    link: Regex,
    tag: Regex,
    slanted: Regex,
}

impl Headings {
    fn new() -> Option<Self> {
        Some(Self {
            picture: Regex::new(r"!\[[^\[\]]*\]\([^()]*\)").ok()?,
            link: Regex::new(r"\[([^\[\]]*)\]\([^()]*\)").ok()?,
            tag: Regex::new(r"</?[A-Za-z][^<>]*>").ok()?,
            slanted: Regex::new(r"\b_+(\S(?:.*?\S)?)_+\b").ok()?,
        })
    }

    fn sections(&self, text: &str) -> BTreeSet<String> {
        let mut times: BTreeMap<String, usize> = BTreeMap::new();
        let mut sections = BTreeSet::new();
        for heading in parts(text).into_iter().filter(|part| part.is_heading) {
            let name = self.name(&heading.text);
            let before = times.entry(name.clone()).or_default();
            sections.insert(if *before == 0 { name } else { format!("{name}-{before}") });
            *before += 1;
        }
        sections
    }

    fn name(&self, heading: &str) -> String {
        let words = spelled(heading, |c| match c {
            '_' => Some(UNDERSCORE),
            c => stays(c).then_some(c),
        });
        let words = self.picture.replace_all(&words, "");
        let words = self.link.replace_all(&words, "$1");
        let words = self.tag.replace_all(&words, "");
        let words = self.slanted.replace_all(&words, "$1").replace(UNDERSCORE, "_");
        words
            .trim()
            .to_lowercase()
            .chars()
            .filter(|c| stays(*c))
            .map(|c| if c == ' ' { '-' } else { c })
            .collect()
    }
}

/// Whether a section's name keeps `c` of its heading.
fn stays(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | ' ')
}

/// `text` with each character between backticks or behind a backslash as `plain` has it, or without it.
fn spelled(text: &str, plain: impl Fn(char) -> Option<char>) -> String {
    let mut said = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['`', '\\']) {
        let (before, here) = rest.split_at(at);
        said.push_str(before);
        let ticks = here.len() - here.trim_start_matches('`').len();
        let long = if ticks == 0 {
            let next = here.chars().nth(1).filter(char::is_ascii_punctuation);
            said.extend(next.map_or(Some('\\'), &plain));
            1 + next.map_or(0, char::len_utf8)
        } else if let Some(long) = code(here, ticks) {
            said.extend(here.get(..long).unwrap_or_default().chars().filter_map(&plain));
            long
        } else {
            said.push_str(here.get(..ticks).unwrap_or_default());
            ticks
        };
        rest = here.get(long..).unwrap_or_default();
    }
    said + rest
}

/// How long the code is that `text` begins with, its marks included: up to the next run of as many backticks.
fn code(text: &str, ticks: usize) -> Option<usize> {
    let mut at = ticks;
    loop {
        let rest = text.get(at..)?;
        let run = rest.get(rest.find('`')?..)?;
        let long = run.len() - run.trim_start_matches('`').len();
        at = text.len() - run.len() + long;
        if long == ticks {
            return Some(at);
        }
    }
}

/// Lines that Markdown reads together: a paragraph, an item, a row or a heading.
struct Part {
    line: usize,
    text: String,
    is_heading: bool,
}

/// The parts of `text`, without its fenced blocks.
fn parts(text: &str) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut fence: Option<&str> = None;
    // Whether the last part goes on with the next line, and whether that can make a heading of it.
    let (mut open, mut paragraph) = (false, false);
    for (at, line) in text.lines().enumerate() {
        let quoted = line.trim_start_matches([' ', '\t', '>']);
        if let Some(opened) = fence {
            let marks = quoted.trim_end();
            if marks.starts_with(opened) && marks.trim_start_matches(['`', '~']).is_empty() {
                fence = None;
            }
            continue;
        }
        let words = without_marker(quoted);
        let began = opens_fence(words);
        if began.is_some() || quoted.is_empty() {
            (fence, open) = (began, false);
            continue;
        }
        let underline = quoted.trim_end();
        if open && paragraph && ["=", "-"].iter().any(|mark| underline.trim_start_matches(mark).is_empty()) {
            if let Some(last) = parts.last_mut() {
                last.is_heading = true;
            }
            open = false;
            continue;
        }
        let heading = heading(words).filter(|_| !line.starts_with("    "));
        let is_new = !open || heading.is_some() || words.len() < quoted.len() || quoted.starts_with('|');
        match parts.last_mut().filter(|_| !is_new) {
            Some(last) => {
                last.text.push('\n');
                last.text.push_str(line);
            }
            None => {
                let text = heading.unwrap_or(line).to_owned();
                parts.push(Part { line: at + 1, text, is_heading: heading.is_some() });
                paragraph = quoted.len() == line.trim_start().len() && words.len() == quoted.len();
            }
        }
        open = heading.is_none();
    }
    parts
}

/// The marks that open a fenced block at the start of `line`.
fn opens_fence(line: &str) -> Option<&str> {
    ['`', '~'].into_iter().find_map(|mark| {
        let rest = line.trim_start_matches(mark);
        let marks = line.get(..line.len() - rest.len())?;
        (marks.len() >= 3 && !(mark == '`' && rest.contains('`'))).then_some(marks)
    })
}

/// `line` behind the marks of the items it begins, if it begins any.
fn without_marker(line: &str) -> &str {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let after = if rest.len() < line.len() {
        rest.strip_prefix(['.', ')'])
    } else {
        rest.strip_prefix(['-', '*', '+'])
    };
    match after.filter(|after| after.starts_with([' ', '\t'])) {
        Some(after) => without_marker(after.trim_start()),
        None => line,
    }
}

/// The words of the heading `line` is.
fn heading(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches('#');
    let is_one =
        (1..=6).contains(&(line.len() - rest.len())) && (rest.is_empty() || rest.starts_with([' ', '\t']));
    let words = rest.trim();
    let open = words.trim_end_matches('#');
    is_one.then_some(if open.is_empty() || open.ends_with([' ', '\t']) { open.trim_end() } else { words })
}

#[cfg(test)]
#[path = "doc_links_tests.rs"]
mod tests;
