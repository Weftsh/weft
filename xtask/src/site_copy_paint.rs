//! What a style on weft.sh may paint with: the palette of `:root` and the weights Base.astro ships. A colour written
//! where it is used is one the palette does not know, a `var()` no sheet names paints with its fallback or nothing,
//! and a weight no file holds is thickened by the browser.

use std::collections::BTreeSet;

use crate::css::{Char, line_of, parts, read, written};

/// Where the site's faces are named, each with its family and weight: `face("Newsreader", 400, ...)`.
pub(super) const FACES: &str = "web/site/src/layouts/Base.astro";

/// What every sheet may use, read from the whole site before any one is judged.
pub(super) struct Palette {
    /// Every custom property some sheet or component sets, `--clay` and `--i` alike.
    pub(super) names: BTreeSet<String>,
    /// Each weight that has a file, with the `var()` that names its family: `("--serif", "400")`.
    pub(super) weights: BTreeSet<(&'static str, String)>,
}

impl Palette {
    pub(super) fn of<'a>(sources: impl Iterator<Item = &'a str>, faces: &str) -> Self {
        let mut names = BTreeSet::new();
        for source in sources {
            for (at, _) in source.match_indices("--") {
                let name = name_at(source, at);
                if source.get(at + name.len()..).is_some_and(|after| after.starts_with(':')) {
                    names.insert(name.to_owned());
                }
            }
        }
        let weight = |line: &str| {
            let (family, rest) = line.trim().strip_prefix("face(\"")?.split_once("\", ")?;
            let named = if family == "Newsreader" { "--serif" } else { "--sans" };
            Some((named, rest.split(',').next()?.trim().to_owned()))
        };
        Self { names, weights: faces.lines().filter_map(weight).collect() }
    }

    fn ships(&self, family: Option<&str>, weight: &str) -> bool {
        self.weights
            .iter()
            .any(|(named, held)| held == weight && family.is_none_or(|family| family == *named))
    }
}

/// The styles of `source`, with all else blanked: a sheet whole, a page's `<style>` blocks.
pub(super) fn styles(file: &str, source: &str) -> String {
    if !file.ends_with(".astro") {
        return source.to_owned();
    }
    let (mut out, mut rest) = (String::new(), source);
    let lines = |text: &str| "\n".repeat(text.matches('\n').count());
    while let Some((before, from)) = rest.split_once("<style") {
        let Some((tag, after)) = from.split_once('>') else { break };
        // Fonts are written inline, by a `set:html` that holds no sheet.
        let (sheet, after) = after.split_once("</style>").unwrap_or((after, ""));
        out.push_str(&lines(before));
        out.push_str(&lines(tag));
        out.push_str(sheet);
        rest = after;
    }
    out
}

/// Each thing `sheet` paints with that the site does not have, with its line.
pub(super) fn problems(sheet: &str, palette: &Palette) -> Vec<(usize, String)> {
    let sheet = read(sheet);
    let mut found = Vec::new();
    // Whether each block open here is the palette's.
    let mut open: Vec<bool> = Vec::new();
    for part in parts(&sheet) {
        let Some((end, said)) = part.split_last() else { continue };
        if end.read == '{' {
            open.push(written(said).ends_with(":root"));
            continue;
        }
        if let Some((property, value)) = declared(said) {
            let line = line_of(said);
            if !open.last().copied().unwrap_or(false)
                && let Some(hex) = words(&value).find(|word| is_hex(word))
            {
                found.push((
                    line,
                    format!("{hex} is a colour of its own: name it in :root, or use one that is there"),
                ));
            }
            for name in value.split("var(").skip(1).map(|after| name_at(after, 0)) {
                if !palette.names.contains(name) {
                    found.push((
                        line,
                        format!("no style names {name}, so this paints with its fallback or nothing"),
                    ));
                }
            }
            if let Some(weight) = unshipped(&property, &value, palette) {
                found.push((
                    line,
                    format!("weight {weight} is not one Base.astro ships, so the browser makes it up"),
                ));
            }
        }
        if end.read == '}' {
            open.pop();
        }
    }
    found
}

fn declared(said: &[Char]) -> Option<(String, String)> {
    let text: String = said.iter().map(|c| c.read).collect();
    let (property, value) = text.split_once(':')?;
    Some((property.trim().to_owned(), value.trim().to_owned()))
}

/// The weight a declaration asks for that no file of its family holds.
fn unshipped(property: &str, value: &str, palette: &Palette) -> Option<String> {
    let numeric =
        |word: &&str| word.len() == 3 && word.ends_with("00") && word.chars().all(|c| c.is_ascii_digit());
    let asked = match property {
        "font-weight" => value.split_whitespace().next(),
        "font" => value.split_whitespace().find(|word| *word == "bold" || numeric(word)),
        _ => None,
    }?;
    let family = ["--serif", "--sans"].into_iter().find(|name| value.contains(*name));
    let known = matches!(asked, "normal" | "inherit") || palette.ships(family, asked);
    (!known).then(|| asked.to_owned())
}

fn words(value: &str) -> impl Iterator<Item = &str> {
    value.split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')')).filter(|word| !word.is_empty())
}

fn is_hex(word: &str) -> bool {
    word.strip_prefix('#')
        .is_some_and(|hex| matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The custom property's name that starts at `at`.
fn name_at(text: &str, at: usize) -> &str {
    let from = text.get(at..).unwrap_or_default();
    let end = from.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).unwrap_or(from.len());
    from.get(..end).unwrap_or_default()
}

#[cfg(test)]
#[path = "site_copy_paint_tests.rs"]
mod tests;
