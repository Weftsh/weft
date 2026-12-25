//! A sheet whose pages take the reader's system font keeps that font from drawing a letter as another sign. With its
//! contextual alternates on, Inter draws the "x" between two digits as a multiplication sign, so a server's id read off
//! the dashboard and typed was another one (#967), and which font a reader has nobody here knows. `font` puts them back
//! on wherever it is written, so a rule that has it turns them off after it.

use std::path::Path;

use crate::css::{Char, apart, at_rule, line_of, parts, read};

/// The pages that name ids in running text and take the reader's font: the dashboard's, and those a chat shows.
const DASHBOARD: &str = "web/dashboard/";
const IN_A_CHAT: &str = "crates/contracts/src/mcp_apps/page.css";

const OFF: &str = "`font-variant-ligatures: no-contextual`";

pub(crate) fn violations(root: &Path, files: &[String]) -> Vec<String> {
    let ours = |file: &&String| (file.starts_with(DASHBOARD) && file.ends_with(".css")) || *file == IN_A_CHAT;
    let mut found = Vec::new();
    for file in files.iter().filter(ours) {
        let Ok(sheet) = std::fs::read_to_string(root.join(file)) else { continue };
        found.extend(left_on(&sheet).into_iter().map(|(line, why)| format!("{file}:{line}: {why}")));
    }
    found
}

/// A block that is open: whether it is the page's own rule, and what it last said of the alternates, with its line.
struct Block {
    of_the_page: bool,
    /// Whether this is no rule but a layer, in which one for the page holds as it does outside.
    layer: bool,
    said: Option<(usize, bool)>,
}

/// Where a sheet that names the system's font leaves its contextual alternates on, each with its line.
fn left_on(sheet: &str) -> Vec<(usize, String)> {
    let sheet = read(sheet);
    let Some(named) = parts(&sheet).find(|part| lower(part).contains("system-ui")) else { return Vec::new() };
    let mut found = Vec::new();
    let mut open: Vec<Block> = Vec::new();
    let mut page_is_off = false;
    for part in parts(&sheet) {
        let (end, text) = match part.split_last() {
            Some((end, text)) if matches!(end.read, '{' | '}' | ';') => (end.read, text),
            _ => (';', part),
        };
        if end == '{' {
            let everywhere = open.iter().all(|block| block.layer);
            open.push(Block {
                of_the_page: everywhere && apart(text, |c| c == ',').any(is_the_page),
                layer: at_rule(text) == "@layer",
                said: None,
            });
            continue;
        }
        if let (Some(block), Some(off)) = (open.last_mut(), turns_off(text)) {
            block.said = Some((line_of(text), off));
        }
        if end == '}'
            && let Some(Block { of_the_page, said: Some((line, off)), .. }) = open.pop()
        {
            page_is_off |= of_the_page && off;
            if !off {
                found.push((
                    line,
                    format!("this lets a font draw a letter as another sign: write {OFF} after it"),
                ));
            }
        }
    }
    if !page_is_off {
        let why = "the reader's system font may draw the x of an id as a multiplication sign";
        found.push((line_of(named), format!("{why}: write {OFF} in the rule for `body`")));
    }
    found
}

/// Whether a declaration turns the alternates off or on; nothing where it leaves them as they are.
fn turns_off(declaration: &[Char]) -> Option<bool> {
    let declaration = lower(declaration);
    let (name, value) = declaration.split_once(':')?;
    let mut words = value.split(|c: char| c.is_whitespace() || c == '!').filter(|word| !word.is_empty());
    match name.trim() {
        "font" | "font-variant" | "font-variant-ligatures" if words.clone().any(as_around_it) => None,
        "font" => Some(false),
        "font-variant" | "font-variant-ligatures" => {
            Some(words.any(|word| matches!(word, "none" | "no-contextual")))
        }
        _ => None,
    }
}

/// Whether a value is the one of the element around it.
fn as_around_it(word: &str) -> bool {
    matches!(word, "inherit" | "unset")
}

fn is_the_page(selector: &[Char]) -> bool {
    matches!(lower(selector).trim(), ":root" | "html" | "body")
}

/// `part` as CSS reads it, where a name's case says nothing.
fn lower(part: &[Char]) -> String {
    part.iter().map(|c| c.read.to_ascii_lowercase()).collect()
}

#[cfg(test)]
#[path = "font_letters_tests.rs"]
mod tests;
