//! Where a package styles its pages with Tailwind, no style sheet of its has an element's rule outside a cascade
//! layer. Tailwind keeps its utilities in one, and a rule in no layer beats every rule in one, whatever either names:
//! a `button { background: transparent }` once took the look of every button, checkbox and radio in the dashboard, and
//! no test failed (#55). A rule for a class of its own reaches only what carries it, so it may stand anywhere.

use std::path::Path;

use crate::css::{Char, apart, at_rule, bracketed, line_of, parts, read, rules, written};

/// What may stand outside a layer though it names no class: the page itself.
const THE_PAGE: [&str; 2] = [":root", "body"];

pub(crate) fn violations(root: &Path, files: &[String]) -> Vec<String> {
    let sheets: Vec<(&str, String)> = files
        .iter()
        .filter(|file| file.starts_with("web/") && file.ends_with(".css"))
        .filter_map(|file| Some((file.as_str(), std::fs::read_to_string(root.join(file)).ok()?)))
        .collect();
    let with_tailwind: Vec<&str> =
        sheets.iter().filter(|(_, sheet)| imports_tailwind(sheet)).map(|(file, _)| package(file)).collect();
    let mut found = Vec::new();
    for (file, sheet) in sheets.iter().filter(|(file, _)| with_tailwind.contains(&package(file))) {
        found.extend(outside_a_layer(sheet).into_iter().map(|(line, selector)| {
            format!(
                "{file}:{line}: `{selector}` in no layer beats every Tailwind utility on what it matches: put the rule in \
                 `@layer base {{ ... }}`, or give it a class of its own"
            )
        }));
    }
    found
}

/// `web/dashboard` of `web/dashboard/app/globals.css`: the sheets of a package style the same pages.
fn package(file: &str) -> &str {
    file.match_indices('/').nth(1).and_then(|(at, _)| file.get(..at)).unwrap_or(file)
}

fn imports_tailwind(sheet: &str) -> bool {
    let sheet = read(sheet);
    parts(&sheet).any(|part| at_rule(part) == "@import" && written(part).contains("tailwindcss"))
}

/// Each selector in no layer that names no class or id of its own, with its line.
fn outside_a_layer(sheet: &str) -> Vec<(usize, String)> {
    let sheet = read(sheet);
    let bare = rules(&sheet, |at_rule| !shelters(at_rule)).into_iter();
    let elements = bare.flat_map(|list| apart(list, |c| c == ',')).filter(|one| of_an_element(one));
    elements.map(|one| (line_of(one), written(one))).collect()
}

/// Whether the blocks of an at-rule hold no rule in no layer: a layer's own, a utility's (Tailwind puts it in its
/// layer), and an animation's steps, which read like elements (`from`, `to`).
fn shelters(at_rule: &str) -> bool {
    matches!(at_rule, "@layer" | "@utility") || at_rule.ends_with("keyframes")
}

/// Whether what a selector matches in the end is any element of a kind (`button`, `.card a`, `[disabled]`, `*`), not
/// one that carries a class or id it names. `&` is the rule around it, judged there.
fn of_an_element(selector: &[Char]) -> bool {
    let compounds = apart(selector, |c| c.is_whitespace() || matches!(c, '>' | '+' | '~'));
    let Some(matched) = compounds.filter(|one| !one.is_empty()).last() else { return false };
    let (mut rest, mut own) = (matched, String::new());
    while let Some((before, held, after)) = bracketed(rest) {
        own.extend(before.iter().map(|c| c.read.to_ascii_lowercase()));
        // One of these has a class when each selector it may match has; what `:not` and `:has` name is another's.
        let one_of = own.ends_with(":is") || own.ends_with(":where");
        if one_of && !apart(held, |c| c == ',').any(of_an_element) {
            return false;
        }
        rest = after;
    }
    own.extend(rest.iter().map(|c| c.read.to_ascii_lowercase()));
    let page = THE_PAGE
        .iter()
        .any(|page| own.strip_prefix(page).is_some_and(|r| r.is_empty() || r.starts_with(':')));
    !page && !own.contains(['.', '#', '&'])
}

#[cfg(test)]
#[path = "css_layers_tests.rs"]
mod tests;
