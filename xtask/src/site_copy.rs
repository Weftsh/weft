//! What weft.sh says and paints with, held to `web/site/README.md` and REVIEW.md's "Design review": the lines a review
//! of every page found by hand, so that none comes back. Words are read where people meet them: the pages, their copy
//! and scripts, and the answers of the keyless tools those pages print.

#[path = "site_copy_paint.rs"]
mod site_copy_paint;
#[path = "site_copy_shown.rs"]
mod site_copy_shown;

use std::collections::BTreeMap;
use std::path::Path;

use site_copy_paint::{FACES, Palette, styles};
use site_copy_shown::{In, shown};

const SITE: &str = "web/site/src/";
/// The keyless tools' answers, printed by the pages under /tools.
const ANSWERS: &str = "bins/control-plane/src/http/tools/";
/// Where the tools' routes are the thing being said: the index that lists each beside its page, and what agents read.
const NAMES_ROUTES: [&str; 3] =
    ["web/site/src/content-tools.ts", "web/site/src/pages/llms.txt.ts", "web/site/src/tools/llms-tools.ts"];
const CATALOG: &str = "web/site/src/data/marketplace-catalog.json";

/// Words that sound like a page and say nothing a reader could check. Each was on a page, or is its neighbour.
const EMPTY_WORDS: [&str; 17] = [
    "at a glance",
    "clean visibility",
    "curated",
    "cutting-edge",
    "effortless",
    "effortlessly",
    "enrich",
    "ergonomics",
    "from day one",
    "game-changing",
    "posture",
    "pre-wired",
    "seamless",
    "seamlessly",
    "supercharge",
    "unleash",
    "world-class",
];
const METHODS: [&str; 5] = ["DELETE", "GET", "PATCH", "POST", "PUT"];
/// Tags that sit in a sentence, where the space around them is the sentence's.
const INLINE: [&str; 8] = ["a", "abbr", "b", "code", "em", "small", "span", "strong"];

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let read = |file: &String| Some((file.clone(), std::fs::read_to_string(root.join(file)).ok()?));
    let sources: BTreeMap<String, String> =
        files.iter().filter(|file| speaks(file)).filter_map(read).collect();
    let open = std::fs::read_to_string(root.join(CATALOG)).is_ok_and(|catalog| is_open(&catalog));
    problems(&sources, open)
}

/// Whether anyone reads what a file says on weft.sh: a test's lines are read by nobody.
fn speaks(file: &str) -> bool {
    let site = file.starts_with(SITE) && !file.ends_with(".json");
    (site || file.starts_with(ANSWERS)) && !file.ends_with(".test.ts") && !file.ends_with("_tests.rs")
}

/// Whether anything in the marketplace can be installed.
fn is_open(catalog: &str) -> bool {
    let catalog: serde_json::Value = serde_json::from_str(catalog).unwrap_or_default();
    let apps = catalog.get("apps").and_then(serde_json::Value::as_array);
    apps.is_some_and(|apps| {
        apps.iter().any(|app| app.get("status").and_then(serde_json::Value::as_str) == Some("available"))
    })
}

fn problems(sources: &BTreeMap<String, String>, open: bool) -> Vec<String> {
    let mut found = Vec::new();
    let faces = sources.get(FACES).map_or("", String::as_str);
    let palette = Palette::of(sources.values().map(String::as_str), faces);
    let mut closings: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (file, source) in sources {
        let mut say = |problems: Vec<(usize, String)>| {
            found.extend(problems.into_iter().map(|(line, why)| format!("{file}:{line}: {why}")));
        };
        if let Some(language) = In::of(file) {
            // A module's own tests are the last thing in it.
            let source = if language == In::Rust { before_tests(source) } else { source };
            let words = Words::of(&shown(source, language));
            say(words.empty());
            say(words.dashes());
            say(words.decisions());
            if !NAMES_ROUTES.contains(&file.as_str()) {
                say(words.routes());
            }
            if !open && file.contains("marketplace") {
                say(words.promises());
            }
            if language == In::Astro {
                say(run_together(&words.shown));
                say(terminals(&words.shown));
                for title in closing_titles(&words.shown) {
                    closings.entry(title).or_default().push(file.clone());
                }
            }
        }
        if file.ends_with(".css") || file.ends_with(".astro") {
            say(site_copy_paint::problems(&styles(file, source), &palette));
        }
    }
    found.extend(closings.into_iter().filter(|(_, pages)| pages.len() > 1).map(|(title, pages)| {
        format!("{}: every page closes with its own words, and these say {title} alike", pages.join(", "))
    }));
    found
}

fn before_tests(source: &str) -> &str {
    source.split_once("#[cfg(test)]").map_or(source, |(before, _)| before)
}

/// What a file shows, and each word in it with where it starts.
struct Words {
    shown: String,
    words: Vec<(usize, String)>,
}

impl Words {
    fn of(shown: &str) -> Self {
        let mut words: Vec<(usize, String)> = Vec::new();
        let mut before = None;
        for (at, c) in shown.char_indices().filter(|(_, c)| c.is_alphanumeric() || *c == '-') {
            match words.last_mut() {
                Some((_, word)) if before == Some(at) => word.push(c),
                _ => words.push((at, c.to_string())),
            }
            before = Some(at + c.len_utf8());
        }
        Self { shown: shown.to_owned(), words }
    }

    fn line(&self, at: usize) -> usize {
        self.shown.get(..at).unwrap_or_default().matches('\n').count() + 1
    }

    /// Where `phrase` is said, on one line or over two.
    fn said<'a>(&'a self, phrase: &'a str) -> impl Iterator<Item = usize> + 'a {
        let parts: Vec<&str> = phrase.split(' ').collect();
        let said = move |held: &&[(usize, String)]| {
            let same = held.iter().zip(&parts).all(|((_, word), part)| word.eq_ignore_ascii_case(part));
            let (first, last) = (held.first().map_or(0, |w| w.0), held.last().map_or(0, |w| w.0));
            same && self.shown.get(first..last).is_some_and(|text| !text.contains(['"', '\'', '<', '>', '.']))
        };
        self.words.windows(phrase.split(' ').count()).filter(said).filter_map(|held| Some(held.first()?.0))
    }

    fn empty(&self) -> Vec<(usize, String)> {
        let why = |word| format!("\"{word}\" says nothing a reader can check: say what Weft does");
        EMPTY_WORDS
            .iter()
            .flat_map(|word| self.said(word).map(move |at| (self.line(at), why(word))))
            .collect()
    }

    fn dashes(&self) -> Vec<(usize, String)> {
        let why = "an em dash in copy: make it two sentences, or use a colon or a comma";
        self.shown.match_indices('\u{2014}').map(|(at, _)| (self.line(at), why.to_owned())).collect()
    }

    /// `(decision 0211)`: ours to know, and nothing to a reader.
    fn decisions(&self) -> Vec<(usize, String)> {
        let numbered = |pair: &&[(usize, String)]| {
            let [(_, word), (_, number)] = pair else { return false };
            word.eq_ignore_ascii_case("decision")
                && number.len() == 4
                && number.chars().all(|c| c.is_ascii_digit())
        };
        let why = "a decision's number in copy: say what was decided, or nothing";
        self.words
            .windows(2)
            .filter(numbered)
            .filter_map(|pair| Some((self.line(pair.first()?.0), why.to_owned())))
            .collect()
    }

    fn routes(&self) -> Vec<(usize, String)> {
        let route = |(at, word): &&(usize, String)| {
            let after = self.shown.get(at + word.len()..).unwrap_or_default();
            METHODS.contains(&word.as_str())
                && after
                    .strip_prefix(" /")
                    .is_some_and(|path| path.starts_with(|c: char| c.is_ascii_alphanumeric()))
        };
        let why = "an API route shown to people: say what happens; llms.txt and /tools name the routes";
        self.words.iter().filter(route).map(|(at, _)| (self.line(*at), why.to_owned())).collect()
    }

    /// Nothing in the marketplace can be installed yet, so nothing there may ask for it or recommend one.
    fn promises(&self) -> Vec<(usize, String)> {
        let asks = |(_, word): &&(usize, String)| matches!(word.as_str(), "Provision" | "Recommended");
        let why = |word| format!("\"{word}\" while no app in {CATALOG} is available: say it is not open yet");
        self.words.iter().filter(asks).map(|(at, word)| (self.line(*at), why(word))).collect()
    }
}

/// A line that ends in a word and the tag that starts the next one: Astro drops the line's end between them, so
/// "runs" and "next build" are printed as "runsnext build". `{" "}` at the end of the line keeps the space.
fn run_together(shown: &str) -> Vec<(usize, String)> {
    let ends_a_word = |line: &str| {
        let mut back = line.chars().rev();
        let last = back.next();
        last.is_some_and(char::is_alphanumeric)
            || (last.is_some_and(|c| ",.;:?!)".contains(c)) && back.next().is_some_and(char::is_alphanumeric))
    };
    let tag = |line: &str| {
        let name = line.strip_prefix('<')?.split(|c: char| !c.is_ascii_alphanumeric()).next()?;
        INLINE.iter().find(|inline| **inline == name).copied()
    };
    let lines: Vec<&str> = shown.lines().map(str::trim).collect();
    let pairs = lines.windows(2).enumerate().filter_map(|(at, pair)| {
        let [before, next] = pair else { return None };
        let tag = tag(next).filter(|_| ends_a_word(before))?;
        let why =
            format!("the space before this <{tag}> is lost with the line's end: end the line with {{\" \"}}");
        Some((at + 2, why))
    });
    pairs.collect()
}

/// A prompt in a page's own markup. What follows one there is written by hand, and says what someone hoped a command
/// prints; `Transcript` draws what one did print, from a file in `web/site/src/data` captured by running it.
fn terminals(shown: &str) -> Vec<(usize, String)> {
    let prompt = |line: &str| {
        line.match_indices("$ ").any(|(at, prompt)| {
            let (before, after) = (line.get(..at), line.get(at + prompt.len()..));
            before.is_some_and(|b| b.trim().is_empty() || b.ends_with(['>', '"', '\'', '`']))
                && after.is_some_and(|a| a.starts_with(|c: char| c.is_ascii_lowercase() || "{$".contains(c)))
        })
    };
    let why = "a terminal written by hand: run the command, keep what it printed in src/data and draw it with Transcript";
    let lines = shown.lines().enumerate().filter(|(_, line)| prompt(line));
    lines.map(|(at, _)| (at + 1, why.to_owned())).collect()
}

/// The title of each closing band a page draws, as it is written: `"..."` or `{HOME.final}`.
fn closing_titles(shown: &str) -> Vec<String> {
    let title = |after: &str| {
        let tag = after.split_once("/>")?.0;
        let title = tag.split_once("title=")?.1;
        let end = if title.starts_with('"') { title.get(1..)?.find('"')? + 2 } else { title.find('}')? + 1 };
        title.get(..end).map(str::to_owned)
    };
    shown.split("<FinalCta").skip(1).filter_map(title).collect()
}

#[cfg(test)]
#[path = "site_copy_tests.rs"]
mod tests;
