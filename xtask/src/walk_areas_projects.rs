//! The projects an area of the walk makes, by the names its text gives them: `weft("projects create shop --repo ...")`,
//! `["projects", "create", "shop", ...]`, and `{ name: "shop", repo: ... }` as the API takes it. A name may be given before,
//! in a `const` or in the list a loop goes over. One known only as the walk runs is held by `makes` in
//! `tools/walk/send.mjs` alone.

use std::collections::BTreeSet;

use super::{field, objects};

const CREATE: &str = "projects create ";

/// Of an area's `text`, without its comments.
pub(super) fn projects(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (at, _) in text.match_indices(CREATE) {
        let (before, rest) = text.split_at(at);
        // What a project is made of comes after its name, so one with nothing behind it is not whole.
        let name = rest.strip_prefix(CREATE).and_then(|rest| rest.split_once(' '));
        found.extend(name.into_iter().flat_map(|(name, _)| names(before, &format!("`{name}`"))));
    }
    for (at, _) in text.match_indices('[') {
        let (before, rest) = text.split_at(at);
        for words in elements(rest).unwrap_or_default().0.windows(3) {
            if let [what, how, name] = words
                && literal(what) == Some("projects")
                && literal(how) == Some("create")
            {
                found.extend(names(before, name));
            }
        }
    }
    for object in objects(text) {
        if let (Some(name), Some(_)) = (field(&object, "name"), field(&object, "repo")) {
            found.extend(names("", name));
        }
    }
    found
}

/// What `said` stands for after the text `before` it: itself where it is a string, and else what its name was given.
fn names(before: &str, said: &str) -> Vec<String> {
    let text = literal(said);
    let name = match text {
        Some(text) => text.strip_prefix("${").and_then(|rest| rest.strip_suffix('}')),
        None => Some(said),
    };
    match (name.filter(|name| is_a_name(name)), text) {
        (Some(name), _) => {
            let (before, values) = given(before, name).unwrap_or_default();
            values.into_iter().flat_map(|value| names(before, value)).collect()
        }
        (None, Some(text)) if !text.contains("${") => vec![text.to_owned()],
        _ => Vec::new(),
    }
}

/// The values the nearest `const` gives `name`, one or a loop's each, and the text before it.
fn given<'a>(before: &'a str, name: &str) -> Option<(&'a str, Vec<&'a str>)> {
    before.rmatch_indices("const ").find_map(|(at, _)| {
        let (earlier, rest) = before.split_at(at);
        let rest = rest.strip_prefix("const ")?.trim_start();
        // `[name, after]` takes the value in the same place of each list.
        let (place, rest) = match elements(rest) {
            Some((names, rest)) => (Some(names.iter().position(|one| *one == name)?), rest),
            None => (None, rest.strip_prefix(name)?),
        };
        let at_place = |value: &'a str| match place {
            Some(place) => elements(value)?.0.get(place).copied(),
            None => Some(value),
        };
        let rest = rest.trim_start();
        if let Some(value) = rest.strip_prefix("= ").map(str::trim_start) {
            let ends = if value.starts_with('[') { None } else { value.find([';', '\n']) };
            let value = ends.and_then(|end| value.get(..end)).unwrap_or(value);
            return Some((earlier, at_place(value).into_iter().collect()));
        }
        let list = rest.strip_prefix("of ")?.trim_start();
        let list = match list.split_once(')') {
            Some((named, _)) if is_a_name(named) => given(earlier, named)?.1.first().copied()?,
            _ => list,
        };
        let each = elements(list).unwrap_or_default().0;
        Some((earlier, each.into_iter().filter_map(at_place).collect()))
    })
}

/// What stands between the commas of the list `text` begins with, and what comes after the list.
fn elements(text: &str) -> Option<(Vec<&str>, &str)> {
    let list = text.strip_prefix('[')?;
    let (mut found, mut from, mut depth, mut quote) = (Vec::new(), 0, 0_usize, None);
    let mut chars = list.char_indices();
    while let Some((at, c)) = chars.next() {
        match (quote, c) {
            (Some(_), '\\') => {
                chars.next();
            }
            (Some(open), _) => quote = (open != c).then_some(open),
            (None, '"' | '\'' | '`') => quote = Some(c),
            (None, ',' | ']') if depth == 0 => {
                found.push(list.get(from..at)?.trim());
                from = at + 1;
                if c == ']' {
                    return Some((found, list.get(from..)?));
                }
            }
            (None, '[' | '(' | '{') => depth += 1,
            (None, ']' | ')' | '}') => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    None
}

/// The text of one string in any of the three quotes a script takes, and of nothing more than that.
pub(super) fn literal(said: &str) -> Option<&str> {
    ['"', '\'', '`'].into_iter().find_map(|quote| {
        said.trim().strip_prefix(quote)?.strip_suffix(quote).filter(|text| !text.contains(quote))
    })
}

fn is_a_name(said: &str) -> bool {
    !said.is_empty() && said.chars().all(|c| c.is_alphanumeric() || "_$".contains(c))
}

#[cfg(test)]
#[path = "walk_areas_projects_tests.rs"]
pub(super) mod tests;
