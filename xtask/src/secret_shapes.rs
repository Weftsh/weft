//! What a credential looks like, for the check that none is ever committed: the keys Weft mints itself, and those of
//! the vendors it and its customers hold keys of. Every prefix is split in two, so this file does not find itself.
//!
//! A file is read once, as bytes, and only a run of 20 or more characters a key can hold is looked at any closer, so
//! that a shape added here costs the check nothing a person would notice.

use std::collections::BTreeMap;
use std::path::Path;

use crate::scan::strip_comments_preserving_newlines;
use crate::security::without_tests;

/// What follows a prefix, and at least how much of it: real keys' lengths, so that a test's short stand-in passes.
enum Body {
    Hex(usize),
    Alphanumeric(usize),
    /// Capitals and digits, as AWS's ids.
    Capitals(usize),
    /// Letters, digits, `_` and `-`.
    UrlSafe(usize),
    /// One of Weft's own signed keys: names, each after a dot, then the signature, 64 hex digits or more.
    Signed,
}

use Body::{Alphanumeric, Capitals, Hex, Signed, UrlSafe};

/// A key of a kind Weft mints is caught whole; `minted` reads the kinds from the code, and refuses one not here.
/// Left out because they are public: PostHog's project key (`phc_`) and an MCP client's id (`PUBLIC`).
const SHAPES: [(&str, Body); 40] = [
    (concat!("wb", "t_"), Hex(64)),
    (concat!("wa", "k1."), Signed),
    (concat!("wa", "k2."), Signed),
    (concat!("ws", "a1."), Signed),
    (concat!("ws", "e1."), Signed),
    (concat!("AK", "IA"), Capitals(16)),
    (concat!("AS", "IA"), Capitals(16)),
    (concat!("gh", "p_"), Alphanumeric(36)),
    (concat!("gh", "o_"), Alphanumeric(36)),
    (concat!("gh", "u_"), Alphanumeric(36)),
    (concat!("gh", "s_"), Alphanumeric(36)),
    (concat!("gh", "r_"), Alphanumeric(36)),
    (concat!("github", "_pat_"), UrlSafe(40)),
    (concat!("sk", "_live_"), Alphanumeric(20)),
    (concat!("sk", "_test_"), Alphanumeric(20)),
    (concat!("rk", "_live_"), Alphanumeric(20)),
    (concat!("rk", "_test_"), Alphanumeric(20)),
    (concat!("wh", "sec_"), Alphanumeric(24)),
    (concat!("xo", "xa-"), UrlSafe(20)),
    (concat!("xo", "xb-"), UrlSafe(20)),
    (concat!("xo", "xe-"), UrlSafe(20)),
    (concat!("xo", "xp-"), UrlSafe(20)),
    (concat!("xo", "xr-"), UrlSafe(20)),
    (concat!("xo", "xs-"), UrlSafe(20)),
    (concat!("xa", "pp-"), UrlSafe(20)),
    (concat!("do", "p_v1_"), Hex(64)),
    (concat!("do", "o_v1_"), Hex(64)),
    (concat!("do", "r_v1_"), Hex(64)),
    (concat!("AI", "za"), UrlSafe(35)),
    (concat!("GOC", "SPX-"), UrlSafe(20)),
    (concat!("np", "m_"), Alphanumeric(36)),
    (concat!("ph", "x_"), Alphanumeric(36)),
    (concat!("sk-", "ant-"), UrlSafe(40)),
    (concat!("sk-", "proj-"), UrlSafe(40)),
    (concat!("lin", "_api_"), Alphanumeric(32)),
    (concat!("lin", "_oauth_"), Alphanumeric(32)),
    (concat!("gl", "pat-"), UrlSafe(20)),
    (concat!("hf", "_"), Alphanumeric(34)),
    (concat!("SG", "."), UrlSafe(22)),
    (concat!("AGE-SECRET", "-KEY-1"), Capitals(50)),
];

/// Weft's settings whose value is 64 hex digits and secret. Not every `WEFT_*_KEY`: the release's public key is public.
const SECRET_SETTINGS: [&str; 3] = ["WEFT_TOKEN", "WEFT_SECRET_KEY", "WEFT_AGENT_TOKEN"];

/// Where Weft mints its keys.
const MINTING: [&str; 3] = ["crates/domain/src/", "crates/adapters/crypto/src/", "crates/application/src/"];
/// The kinds Weft mints that are public on purpose, so that no shape above has to catch them.
const PUBLIC: [&str; 1] = ["wmc1"];
/// How many kinds that are not public there are at least. Fewer found, and `kinds` no longer reads how they are minted.
const KINDS: usize = 5;

/// The shortest run of characters that can be any of them.
const LEAST: usize = 20;

/// Every line of these files that holds what looks like a credential.
pub(crate) fn found(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files {
        match std::fs::read(root.join(file)) {
            Ok(bytes) => problems.extend(lines(&bytes).into_iter().map(|line| {
                format!("{file}:{line}: looks like a credential. Remove it, rotate it, and read it from the environment")
            })),
            // Git still lists a file taken away and not yet committed, and a link may lead to a folder or nowhere.
            Err(_) if !root.join(file).is_file() => {}
            Err(why) => problems.push(format!("{file}: could not be read for credentials: {why}")),
        }
    }
    problems
}

/// Each kind of key minted in `MINTING` that `SHAPES` does not know, so that a key of it could be committed unseen.
pub(crate) fn minted(root: &Path, files: &[String]) -> Vec<String> {
    unknown(files, |file| std::fs::read_to_string(root.join(file)).ok())
}

/// `minted`, of `files` whose texts `read` gives.
fn unknown(files: &[String], read: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut found = BTreeMap::new();
    for file in files.iter().filter(|file| {
        file.ends_with(".rs")
            && !file.ends_with("_tests.rs")
            && MINTING.iter().any(|dir| file.starts_with(dir))
    }) {
        for kind in kinds(&read(file).unwrap_or_default()) {
            found.entry(kind).or_insert(file);
        }
    }
    let mut problems = Vec::new();
    if found.len() < KINDS {
        problems.push(format!(
            "xtask/src/secret_shapes.rs: found {} kinds of key minted in {}, and there are at least {KINDS}: `kinds` no \
             longer reads how keys are minted, so a new kind would go unseen",
            found.len(),
            MINTING.join(", ")
        ));
    }
    let known = |kind: &str| SHAPES.iter().any(|(prefix, _)| prefix.trim_end_matches(['.', '_']) == kind);
    problems.extend(found.iter().filter(|(kind, _)| !known(kind)).map(|(kind, file)| {
        format!("{file}: mints keys that start with `{kind}`: add their shape to xtask/src/secret_shapes.rs")
    }));
    problems
}

/// The kinds of key the code of `text` mints, but for the public ones: `"wak1"` or `"wak1.`, and `"wbt_{`.
fn kinds(text: &str) -> Vec<String> {
    let written = |text: &str| -> Vec<String> {
        text.match_indices("\"w").filter_map(|(at, _)| kind(text.get(at + 1..)?)).collect()
    };
    // Few files hold any, and reading comments out of every one would take most of the check's time.
    if written(text).is_empty() {
        return Vec::new();
    }
    written(&without_tests(&strip_comments_preserving_newlines(text)))
}

/// The kind of key that `string`, what follows an opening quote, begins with.
fn kind(string: &str) -> Option<String> {
    let (word, rest) = string.split_at(string.find(|c: char| !c.is_ascii_alphanumeric())?);
    let versioned =
        word.len() == 4 && word.ends_with(|c: char| c.is_ascii_digit()) && rest.starts_with(['"', '.']);
    let filled = word.len() == 3 && rest.starts_with("_{");
    ((versioned || filled) && !PUBLIC.contains(&word)).then(|| word.to_owned())
}

/// The numbers of the lines that hold a credential, whatever else the bytes are.
fn lines(bytes: &[u8]) -> Vec<usize> {
    let mut found = Vec::new();
    for (number, line) in bytes.split(|b| *b == b'\n').enumerate() {
        if line.len() < LEAST {
            continue;
        }
        let mut at = 0;
        let caught =
            line.split(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))).any(|run| {
                let before = line.get(..at).unwrap_or_default();
                at += run.len() + 1;
                if run.len() < LEAST {
                    return run.starts_with(b"KEY-----") && ends_a_private_keys_header(before);
                }
                is_a_key(run) || is_a_secret_settings_value(before, run)
            });
        if caught {
            found.push(number + 1);
        }
    }
    found
}

fn is_a_key(run: &[u8]) -> bool {
    SHAPES.iter().any(|(prefix, body)| {
        run.windows(prefix.len()).enumerate().any(|(at, window)| {
            window == prefix.as_bytes() && {
                let rest = run.get(at + prefix.len()..).unwrap_or_default();
                match body {
                    Hex(least) => counted(rest, |b| b.is_ascii_hexdigit()) >= *least,
                    Alphanumeric(least) => counted(rest, |b| b.is_ascii_alphanumeric()) >= *least,
                    Capitals(least) => {
                        counted(rest, |b| b.is_ascii_uppercase() || b.is_ascii_digit()) >= *least
                    }
                    UrlSafe(least) => counted(rest, |b| b != b'.') >= *least,
                    Signed => {
                        rest.split(|b| *b == b'.').any(|part| counted(part, |b| b.is_ascii_hexdigit()) >= 64)
                    }
                }
            }
        })
    })
}

fn counted(bytes: &[u8], allowed: impl Fn(u8) -> bool) -> usize {
    bytes.iter().take_while(|b| allowed(**b)).count()
}

/// 64 hex digits right after one of Weft's secret settings' names: `NAME=…`, `NAME: "…"`, `"NAME": "…"`; or after
/// `Bearer`, as the call that sends one is written.
fn is_a_secret_settings_value(before: &[u8], run: &[u8]) -> bool {
    run.len() == 64 && run.iter().all(u8::is_ascii_hexdigit) && {
        let mut name = before;
        while let [rest @ .., b'=' | b':' | b' ' | b'"' | b'\'' | b',' | b'('] = name {
            name = rest;
        }
        name.ends_with(b"Bearer") || SECRET_SETTINGS.iter().any(|setting| name.ends_with(setting.as_bytes()))
    }
}

/// Whether what comes before `KEY-----` is the rest of a private key's first line.
fn ends_a_private_keys_header(before: &[u8]) -> bool {
    before.ends_with(b"PRIVATE ") && before.windows(10).any(|w| w == concat!("-----", "BEGIN").as_bytes())
}

#[cfg(test)]
#[path = "secret_shapes_tests.rs"]
mod tests;
