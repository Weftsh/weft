//! Whom a program trusts is decided in one place: an HTTP client comes from `weft_reach::Trust`, which goes by the
//! authorities `SSL_CERT_FILE` names where Mozilla's refuse a certificate. A client that a program or an adapter makes
//! for itself decides it alone, and one after the other could not be used behind a proxy with its own certificate. So
//! each way `ureq` has to a client is refused in what ships of them, but for the files listed here, each with its reason.
//!
//! Each file is read alone, with the names it brings in itself. Not seen: a name of `ureq`'s that another file brings in
//! (`use super::Agent;`), `ureq` under another name in a `Cargo.toml`, and what a type alone says is `ureq`'s: a `Config`
//! (`let config: Config = Default::default();`), and a client made of one (`let http: Agent = config.into();`).

use std::collections::HashMap;
use std::path::Path;

use super::{Code, only_tests, without_tests};
use crate::scan::{blank_literals, strip_comments_preserving_newlines};
use crate::unnamed_files::{Module, modules};

/// Why files may make a client of their own, and which.
type Listed<'a> = (&'a str, &'a [&'a str]);

const LISTED: &[Listed] = &[
    (
        "it calls this server alone, over plain HTTP",
        &[
            "bins/agent/src/after_release.rs",
            "bins/agent/src/crons.rs",
            "bins/agent/src/deliveries.rs",
            "bins/agent/src/services/health.rs",
            "bins/agent/src/smoke.rs",
        ],
    ),
    (
        "a mirror's own authorities are the only ones it goes by (decision 0069)",
        &["crates/adapters/toolchains/src/fetch.rs"],
    ),
    (
        "`only_to` judges each address a team's endpoint resolves to (decision 0111)",
        &["crates/adapters/s3/src/lib.rs"],
    ),
    ("not moved yet: #2226", &["bins/agent/src/folder.rs"]),
    ("not moved yet: #2230", &["bins/agent/src/client_roots.rs", "bins/agent/src/release_check.rs"]),
    ("not moved yet: #2231", &["bins/cli/src/blobs.rs", "bins/cli/src/client.rs", "bins/cli/src/logs.rs"]),
    (
        "not moved yet: #2232",
        &[
            "crates/adapters/cloud/src/lib.rs",
            "crates/adapters/cloudflare/src/api.rs",
            "crates/adapters/digitalocean-dns/src/api.rs",
            "crates/adapters/route53/src/api.rs",
        ],
    ),
    (
        "not moved yet: #2233",
        &[
            "crates/adapters/posthog/src/lib.rs",
            "crates/adapters/stripe/src/api.rs",
            "crates/adapters/vercel/src/lib.rs",
            "crates/adapters/webrisk/src/lib.rs",
        ],
    ),
];

/// The functions of `ureq` itself that make a client, or make one for the one call.
const FUNCTIONS: [&str; 11] =
    ["agent", "run", "get", "post", "put", "delete", "head", "options", "connect", "patch", "trace"];
const OF_AGENT: [&str; 5] = ["config_builder", "from", "new_with_config", "new_with_defaults", "with_parts"];
const OF_CONFIG: [&str; 2] = ["builder", "default"];
/// Called on what a file may have without a word of `ureq`: on a request, which `ureq` then sends with a client of its
/// own, and on a client's settings, which make another client that goes by no authorities but `ureq`'s.
const ON_A_VALUE: [&str; 2] = ["with_default_agent", "new_agent"];

pub(super) fn shape(root: &Path, code: &[Code]) -> Vec<String> {
    let ours = code.iter().map(|(file, _)| file).filter(|file| {
        (file.starts_with("bins/") || file.starts_with("crates/adapters/")) && file.ends_with(".rs")
    });
    // As they are written: a line of a string that looks like a comment is gone from `code`, and its quote with it.
    let read = |file: &String| Some((file.clone(), std::fs::read_to_string(root.join(file)).ok()?));
    judge(&ours.filter_map(read).collect::<Vec<_>>(), LISTED)
}

fn judge(files: &[Code], listed: &[Listed]) -> Vec<String> {
    let mut named = Named::new();
    let made: Vec<_> = files
        .iter()
        .map(|(file, text)| (file.as_str(), clients(text)))
        .filter(|(file, clients)| !clients.is_empty() && !tests_alone(file, files, &mut named))
        .collect();
    let may = |file: &str| listed.iter().any(|(_, listed)| listed.contains(&file));
    let mut found = Vec::new();
    for (file, clients) in made.iter().filter(|(file, _)| !may(file)) {
        found.extend(clients.iter().map(|(line, how)| {
            format!(
                "{file}:{line}: `{how}` makes an HTTP client that decides alone whom it trusts: make it with \
                 `weft_reach::Trust`, or list the file in xtask/src/security/one_client.rs with why it may"
            )
        }));
    }
    for (why, listed) in listed {
        let gone = listed.iter().filter(|listed| !made.iter().any(|(file, _)| file == *listed));
        found.extend(gone.map(|file| {
            format!(
                "xtask/src/security/one_client.rs lists {file} ({why}), which is gone or makes no client of its own any \
                 more: take it off the list"
            )
        }));
    }
    found
}

/// By file the modules it names, each with whether only its tests have it. Reading them is most of what this check may
/// take, so a file is read once for all the clients beside it.
type Named<'a> = HashMap<&'a str, Vec<(Module, bool)>>;

fn named_by(text: &str) -> Vec<(Module, bool)> {
    let tests = only_tests(text);
    let tests: Vec<_> = tests.lines().map(|line| !line.is_empty()).collect();
    let of_tests = |module: Module| {
        let alone = tests.get(module.line).is_some_and(|test| *test);
        (module, alone)
    };
    modules(text).into_iter().map(of_tests).collect()
}

/// Whether `file` is a module that only tests build: a file that names it says so, and none names it for what ships.
fn tests_alone<'a>(file: &str, files: &'a [Code], named: &mut Named<'a>) -> bool {
    let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
    let above = format!("{dir}.rs");
    // What a file that names this one says, in one of the two ways there are.
    let (by_mod, by_path) = (format!("mod {}", name.trim_end_matches(".rs")), format!("\"{name}\""));
    let mut said = Vec::new();
    for (other, text) in files.iter().filter(|(other, _)| other.starts_with(dir)) {
        let beside = other.rsplit_once('/').filter(|(of, _)| *of == dir).map(|(_, other)| other);
        if (beside.is_none() && *other != above) || !(text.contains(&by_mod) || text.contains(&by_path)) {
            continue;
        }
        // Rust looks for `mod x;` beside these alone. Any other file has its modules in the folder of its own name.
        let by_name = beside.is_none_or(|other| ["lib.rs", "main.rs", "mod.rs"].contains(&other));
        let names = |module: &Module| match &module.path {
            _ if module.inline => false,
            Some(path) => beside.is_some() && path == name,
            None => by_name && name.strip_suffix(".rs") == Some(module.name.as_str()),
        };
        let modules = named.entry(other).or_insert_with(|| named_by(text));
        said.extend(modules.iter().filter(|(module, _)| names(module)).map(|(_, tests)| *tests));
    }
    !said.is_empty() && said.into_iter().all(|tests| tests)
}

/// Each place where what ships of `text` makes a client with `ureq`: its line, and the way it does.
fn clients(text: &str) -> Vec<(usize, String)> {
    // Most files name neither, and reading comments out of every one is most of what this check would take.
    if !text.contains("ureq") && !ON_A_VALUE.iter().any(|function| text.contains(function)) {
        return Vec::new();
    }
    let code = without_tests(&blank_literals(&strip_comments_preserving_newlines(text)));
    let tokens = Tokens::of(&code);
    let (paths, brought) = tokens.paths();
    let mut found = Vec::new();
    let mut names = vec![("ureq", vec!["ureq"])];
    // One name may stand for a path that begins with another, brought in above it or below.
    let mut unknown = brought;
    loop {
        let (known, rest): (Vec<_>, Vec<_>) =
            unknown.into_iter().partition(|(_, path)| whole(&path.words, &names).is_some());
        if known.is_empty() {
            break;
        }
        for (name, path) in known {
            let Some(of) = whole(&path.words, &names) else { continue };
            match of.as_slice() {
                // Brought in to be called and for nothing else.
                of if makes(of) => found.push((path.line, of.join("::"))),
                ["ureq", "*"] => {
                    let all = FUNCTIONS.into_iter().chain(["Agent", "config"]);
                    names.extend(all.map(|name| (name, vec!["ureq", name])));
                }
                ["ureq", "config", "*"] => names.push(("Config", vec!["ureq", "config", "Config"])),
                _ => names.push((name, of)),
            }
        }
        unknown = rest;
    }
    for path in paths {
        if let Some(function) = path.words.last().filter(|last| ON_A_VALUE.contains(last))
            // Alone it is a name of the file's own.
            && (path.words.len() > 1 || (path.of_a_value && path.called))
        {
            found.push((path.line, format!(".{function}()")));
        } else if !path.of_a_value
            && let Some(of) = whole(&path.words, &names)
            && makes(&of)
            // `get` alone may be a name of the file's own, where all of `ureq` is brought in with a `*`.
            && (path.words.len() > 1 || path.called)
        {
            found.push((path.line, of.join("::")));
        }
    }
    found.sort();
    // `<Config as Trait>::new_agent()` is read as a whole, and its end again.
    found.dedup();
    found
}

fn makes(path: &[&str]) -> bool {
    match path {
        ["ureq", function] => FUNCTIONS.contains(function),
        ["ureq", "Agent", function] => OF_AGENT.contains(function),
        ["ureq", "config", "Config", function] => OF_CONFIG.contains(function),
        _ => false,
    }
}

/// `path` from `ureq` on, when its first word is one of `names`, each with the path it stands for.
fn whole<'a>(path: &[&'a str], names: &[(&'a str, Vec<&'a str>)]) -> Option<Vec<&'a str>> {
    let path = path.strip_prefix(&["self"]).unwrap_or(path);
    let (first, rest) = path.split_first()?;
    let (_, of) = names.iter().find(|(name, _)| name == first)?;
    Some(of.iter().chain(rest).copied().collect())
}

/// A path as a file says it (`ureq::Agent::config_builder`), and the line it ends on.
struct Said<'a> {
    words: Vec<&'a str>,
    line: usize,
    /// It is what a value or a type has (`self.http.get`).
    of_a_value: bool,
    called: bool,
}

/// Code as its words, its `::` and its other signs, each with its line.
struct Tokens<'a>(Vec<(usize, &'a str)>);

impl<'a> Tokens<'a> {
    fn of(code: &'a str) -> Self {
        let (mut found, mut line, mut rest) = (Vec::new(), 1, code);
        while let Some(first) = rest.chars().next() {
            let word = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
            let sign = if rest.starts_with("::") { 2 } else { first.len_utf8() };
            let (token, after) = rest.split_at(if word > 0 { word } else { sign });
            if first == '\n' {
                line += 1;
            }
            if !first.is_whitespace() {
                found.push((line, token));
            }
            rest = after;
        }
        Self(found)
    }

    fn at(&self, at: usize) -> &'a str {
        self.0.get(at).map_or("", |(_, token)| token)
    }

    fn before(&self, at: usize, by: usize) -> &'a str {
        at.checked_sub(by).map_or("", |at| self.at(at))
    }

    /// Every path the code says, and apart from them each that it gives a name (`use`, `extern crate`, `type`).
    fn paths(&self) -> (Vec<Said<'a>>, Vec<(&'a str, Said<'a>)>) {
        let (mut said, mut brought) = (Vec::new(), Vec::new());
        let mut at = 0;
        while at < self.0.len() {
            match self.at(at) {
                // `use<'a>` says what a type borrows.
                "use" if self.at(at + 1) != "<" => at = self.brings(at + 1, &[], &mut brought),
                "crate" if self.before(at, 1) == "extern" => at = self.brings(at + 1, &[], &mut brought),
                "type" if self.at(at + 2) == "=" => {
                    let (path, _) = self.path(at + 3);
                    brought.push((self.at(at + 1), path));
                    // Its path is read again as any other.
                    at += 3;
                }
                // The name a function is given here.
                "fn" => at += 2,
                token if token.starts_with(is_word) => {
                    let (path, end) = self.path(at);
                    said.push(path);
                    at = end;
                }
                _ => at += 1,
            }
        }
        (said, brought)
    }

    /// The path that starts at `at`, and where to read on: after it, or at what its `as` says, so that nothing is hidden
    /// by a `<` and an `as` that are a comparison's (`a < b as u64`).
    fn path(&self, at: usize) -> (Said<'a>, usize) {
        let from = if self.at(at) == "::" { at + 1 } else { at };
        let (mut words, mut end, mut unread) = (vec![self.at(from)], from + 1, None);
        // `<ureq::config::Config as Default>::default()` is `ureq::config::Config::default()`.
        let quoted = matches!((self.before(at, 2), self.before(at, 1)), (_, "<") | ("<", "::"));
        loop {
            if self.at(end) == "::" && self.at(end + 1).starts_with(is_word) {
                words.push(self.at(end + 1));
                end += 2;
            } else if quoted
                && self.at(end) == "as"
                && let Some(closed) = self.closed(end)
            {
                unread = Some(end + 1);
                end = closed;
            } else if quoted && self.at(end) == ">" && self.at(end + 1) == "::" {
                end += 1;
            } else {
                break;
            }
        }
        // `..Config::default()` is no value's.
        let of_a_value = match (self.before(at, 2), self.before(at, 1)) {
            (before, ".") => before != ".",
            (">", "::") => true,
            _ => false,
        };
        let line = self.0.get(end - 1).map_or(0, |(line, _)| *line);
        (Said { words, line, of_a_value, called: self.at(end) == "(" }, unread.unwrap_or(end))
    }

    /// Where the `<` that is open at `at` closes, when it does before a block or the end of a statement.
    fn closed(&self, mut at: usize) -> Option<usize> {
        // `as From<Config>>` has a `>` of its own before the one that ends it.
        let mut open = 0;
        loop {
            match self.at(at) {
                ">" if open == 0 => return Some(at),
                ">" => open -= 1,
                "<" => open += 1,
                "" | "{" | "}" | ";" => return None,
                _ => {}
            }
            at += 1;
        }
    }

    /// What the tree of a `use` at `at` brings in under `within`, each with its name, and where the tree is over.
    fn brings(&self, mut at: usize, within: &[&'a str], brought: &mut Vec<(&'a str, Said<'a>)>) -> usize {
        let mut words = within.to_vec();
        let mut name = None;
        loop {
            match self.at(at) {
                "::" => {}
                "{" => {
                    while matches!(self.at(at), "{" | ",") {
                        at = self.brings(at + 1, &words, brought);
                    }
                    return at + 1;
                }
                "as" => {
                    name = Some(self.at(at + 1));
                    at += 1;
                }
                word if word == "*" || word.starts_with(is_word) => words.push(word),
                _ => break,
            }
            at += 1;
        }
        // Nothing stands after the last comma of a list.
        if words.len() == within.len() {
            return at;
        }
        // `use ureq::{self}` brings in `ureq`.
        if words.len() > 1 && words.last() == Some(&"self") {
            words.pop();
        }
        if let Some(name) = name.or(words.last().copied()) {
            let line = self.0.get(at.saturating_sub(1)).map_or(0, |(line, _)| *line);
            brought.push((name, Said { words, line, of_a_value: false, called: false }));
        }
        at
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[cfg(test)]
#[path = "one_client_tests.rs"]
mod tests;
