//! Static gate: a link from one of the repository's Markdown files to another, or to a section of one, leads somewhere.
//! Three in `docs/working/known-fixes.md` were written as seen from the root and led nowhere (#2038). Pictures are held to
//! it as links are, and a target that begins with `/` is read from the root, as GitHub does.
//!
//! Links written as `[words][name]`, with `[name]: target` below, are refused, not read: the line with the target is what
//! is refused, as without one GitHub shows no link.
//!
//! A heading can be renamed and keep its old name for what links to it, with `<a id="old-name"></a>` above it.
//!
//! Not seen: `<a href>` and `<img src>`, and a `#L10` in a file that is not Markdown. Nothing is asked of the network.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use regex_lite::Regex;

/// `[name]: target` at the start of a line, but not a footnote's `[^1]:`. Where GitHub reads no target in it, under a
/// paragraph say, the link that names it is none either.
const DEFINED_BELOW: &str =
    r#"\A[\s>#*+-]*(?:\d+[.)]\s+)?\[[^\s\[\]^][^\[\]]*\]:[\s>]*([^\s>]\S*) *(?m:$|["'(].*$)"#;
/// `<a id="…">`, which names a section as a heading does.
const KEPT: &str = r#"(?i)<a\s(?:[^<>]*\s)?id\s*=\s*(?:"([^"<>]+)"|'([^'<>]+)')"#;
/// Stands for the `^` of what GitHub takes for no footnote.
const NO_FOOTNOTE: char = '\u{1}';
/// What is left to do about a line that stays as its release has it (`changelog_gate.rs`).
const RELEASED: &str = "; a released line is not edited, so mend it where it leads: keep a section's old name as \
                        `<a id=\"…\"></a>` where the section was, or leave a stub at the old path of a moved file";

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let Some(reader) = Reader::new() else {
        return vec!["xtask/src/doc_links.rs: an expression of its own does not read".to_owned()];
    };
    let mut tree = Tree::of(root, files, &reader);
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
        let to_do = if file == "CHANGELOG.md" { RELEASED } else { "" };
        let read = reader.read(&text);
        let mut wrong: Vec<(usize, String)> = Vec::new();
        for (line, to) in read.links {
            let why = tree.leads_nowhere(file, &to);
            wrong.extend(why.map(|why| (line, format!("the link `{to}` leads nowhere: {why}{to_do}"))));
        }
        wrong.extend(read.no_links.into_iter().map(|line| {
            let why = "GitHub reads no link at this `](`: write a space in a target as `%20`, what is no link between \
                       backticks, and an empty line between a tag of HTML and the Markdown under it";
            (line, why.to_owned())
        }));
        wrong.extend(read.below.into_iter().map(|(line, to)| {
            let why =
                format!("`{to}` is the target of a link written as `[words][name]`: write `[words](target)`");
            (line, why)
        }));
        wrong.sort_by_key(|(line, _)| *line);
        problems.extend(wrong.into_iter().map(|(line, why)| format!("{file}:{line}: {why}")));
    }
    problems
}

/// What a link can lead to.
struct Tree<'a> {
    root: &'a Path,
    files: BTreeSet<&'a str>,
    folders: BTreeSet<&'a str>,
    reader: &'a Reader,
    /// The names of the sections of each file a link asked for.
    sections: BTreeMap<String, BTreeSet<String>>,
}

impl<'a> Tree<'a> {
    fn of(root: &'a Path, files: &'a [String], reader: &'a Reader) -> Self {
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
        Self { root, files, folders, reader, sections: BTreeMap::new() }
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
        // GitHub's own, which says how to show the file: `?raw=true`, `?plain=1`.
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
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
        let has_no_sections = !to.ends_with(".md") || query.split('&').any(|asked| asked == "plain=1");
        if section.is_empty() || has_no_sections {
            return None;
        }
        let section = decoded(section);
        if !self.sections.contains_key(&to) {
            let text = std::fs::read_to_string(self.root.join(&to)).unwrap_or_default();
            self.sections.insert(to.clone(), self.reader.read(&text).sections);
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

/// What a Markdown file says of links, as GitHub reads it. Each with its line.
#[derive(Default)]
struct Read {
    /// Where each link and picture leads.
    links: Vec<(usize, String)>,
    /// Each `](` that is neither code nor a link.
    no_links: Vec<usize>,
    /// Each target that is written as `[name]: target`.
    below: BTreeMap<usize, String>,
    /// The names of its sections, by its headings and by each `<a id="…">`.
    sections: BTreeSet<String>,
}

/// Where the links and pictures of a Markdown file lead.
pub(crate) fn links(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    events(text, |event, _| {
        if let Some(to) = target(event) {
            found.push(to.to_owned());
        }
    });
    found
}

/// Where the link or picture that `event` begins leads, when that is written behind its words.
fn target<'a>(event: &'a Event) -> Option<&'a str> {
    match event {
        Event::Start(
            Tag::Link { link_type: LinkType::Inline, dest_url, .. }
            | Tag::Image { link_type: LinkType::Inline, dest_url, .. },
        ) => Some(dest_url),
        _ => None,
    }
}

/// Gives `see` each event of `text` with its place, and then what GitHub takes for `[name]: target`.
fn events(text: &str, mut see: impl FnMut(&Event, Range<usize>)) -> Vec<(Range<usize>, String)> {
    let github = Options::ENABLE_TABLES
        | Options::ENABLE_GFM
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS;
    let text = without_spaced_footnotes(text);
    let events = Parser::new_ext(&text, github).into_offset_iter();
    let below =
        events.reference_definitions().iter().filter(|(name, _)| !name.starts_with(['^', NO_FOOTNOTE]));
    let below = below.map(|(_, defined)| (defined.span.clone(), defined.dest.to_string())).collect();
    events.for_each(|(event, place)| see(&event, place));
    below
}

/// `text`, as long as it was, with `[^a b]:` as no footnote: GitHub takes no space in the name of one, and the parser does.
fn without_spaced_footnotes(text: &str) -> String {
    let mut said = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("[^") {
        let name = after.split_once(']').filter(|(_, behind)| behind.starts_with(':')).map(|(name, _)| name);
        let is_spaced = name.is_some_and(|name| name.contains([' ', '\t']));
        said.push_str(before);
        said.push('[');
        said.push(if is_spaced { NO_FOOTNOTE } else { '^' });
        rest = after;
    }
    said + rest
}

struct Reader {
    defined_below: Regex,
    kept: Regex,
}

impl Reader {
    fn new() -> Option<Self> {
        Some(Self { defined_below: Regex::new(DEFINED_BELOW).ok()?, kept: Regex::new(KEPT).ok()? })
    }

    fn read(&self, text: &str) -> Read {
        let mut read = Read::default();
        let line = |at: usize| line_of(text, at);
        // Where each link that is open leads.
        let mut open: Vec<Option<String>> = Vec::new();
        // Where the `](` of each link stands.
        let mut own = BTreeSet::new();
        let mut code: Vec<Range<usize>> = Vec::new();
        let mut heading: Option<String> = None;
        let mut pictures = 0;
        let mut times: BTreeMap<String, usize> = BTreeMap::new();
        // How far the events before this one reach.
        let mut last = 0;
        let below = events(text, |event, place| {
            match event {
                Event::Start(Tag::Link { .. }) => open.push(target(event).map(str::to_owned)),
                Event::Start(Tag::Image { .. }) => {
                    open.push(target(event).map(str::to_owned));
                    pictures += 1;
                }
                Event::End(end @ (TagEnd::Link | TagEnd::Image)) => {
                    if let Some(to) = open.pop().flatten() {
                        let mark = text.get(last..place.end).and_then(|rest| rest.find("]("));
                        let at = mark.map_or(place.start, |mark| last + mark);
                        own.insert(at);
                        read.links.push((line(at), to));
                    }
                    pictures -= usize::from(*end == TagEnd::Image);
                }
                Event::Start(Tag::CodeBlock(_)) | Event::Code(_) => code.push(place.clone()),
                Event::Start(Tag::Heading { .. }) => heading = Some(String::new()),
                Event::End(TagEnd::Heading(_)) => {
                    let name = named(&heading.take().unwrap_or_default());
                    let before = times.entry(name.clone()).or_default();
                    read.sections.insert(if *before == 0 { name } else { format!("{name}-{before}") });
                    *before += 1;
                }
                Event::Start(Tag::HtmlBlock) | Event::InlineHtml(_) => {
                    let html = text.get(place.clone()).unwrap_or_default();
                    let kept =
                        self.kept.captures_iter(html).filter_map(|found| found.get(1).or(found.get(2)));
                    read.sections.extend(kept.map(|name| name.as_str().to_owned()));
                }
                _ => {}
            }
            if let (Event::Text(words) | Event::Code(words) | Event::FootnoteReference(words), 0) =
                (event, pictures)
                && let Some(heading) = &mut heading
            {
                heading.push_str(words);
            }
            last = if matches!(event, Event::Start(_)) { place.start } else { place.end };
        });
        let is_code = |at: usize| code.iter().any(|code| code.contains(&at));
        let is_escaped = |at: usize| {
            let before = text.get(..at).unwrap_or_default();
            (before.len() - before.trim_end_matches('\\').len()) % 2 == 1
        };
        let marks = text.match_indices("](").map(|(at, _)| at);
        let no_links = marks.filter(|at| !own.contains(at) && !is_escaped(*at) && !is_code(*at));
        read.no_links = no_links.map(line).collect();
        read.below = self.below(text, below, is_code);
        read
    }

    /// The line and the target of each `[name]: target`: of those GitHub reads, and of what only looks like one.
    fn below(
        &self,
        text: &str,
        defined: Vec<(Range<usize>, String)>,
        is_code: impl Fn(usize) -> bool,
    ) -> BTreeMap<usize, String> {
        let mut below = BTreeMap::new();
        for (at, _) in text.match_indices("]:").filter(|(at, _)| !is_code(*at)) {
            let start = text.get(..at).and_then(|before| before.rfind('\n')).map_or(0, |end| end + 1);
            let found = text.get(start..).and_then(|rest| self.defined_below.captures(rest));
            if let Some(to) = found.and_then(|found| found.get(1)) {
                below.insert(line_of(text, start + to.start()), to.as_str().to_owned());
            }
        }
        for (place, to) in defined {
            let written = text.get(place.clone()).unwrap_or_default();
            let mark = written.find("]:").unwrap_or_default();
            let at = written.get(mark..).and_then(|rest| rest.find(&to)).map_or(0, |at| mark + at);
            below.insert(line_of(text, place.start + at), to);
        }
        below
    }
}

fn line_of(text: &str, at: usize) -> usize {
    1 + text.get(..at).unwrap_or_default().matches('\n').count()
}

/// The section that a heading of these words makes.
fn named(heading: &str) -> String {
    let kept = heading.trim().to_lowercase();
    let kept = kept.chars().filter(|c| c.is_alphanumeric() || "_- ".contains(*c));
    kept.map(|c| if c == ' ' { '-' } else { c }).collect()
}

#[cfg(test)]
#[path = "doc_links_tests.rs"]
mod tests;
