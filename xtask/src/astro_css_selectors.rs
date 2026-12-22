//! Selector tokens from scoped CSS that Astro would stamp with `data-astro-cid-*`.

use crate::css::{Char, apart, bracketed, read, rules};

pub(super) struct Hit {
    /// Its line in the CSS, from 1.
    pub(super) line: usize,
    pub(super) token: String,
}

/// Element, class and id tokens outside `:global(...)` and every other pseudo-class's brackets, keyframes and at-rule
/// headers. What stands inside a rule, another rule too, is not looked at.
pub(super) fn dead_in_css(css: &str) -> Vec<Hit> {
    let sheet = read(css);
    let mut hits = Vec::new();
    for list in rules(&sheet, holds_rules) {
        for selector in apart(list, |c| c == ',') {
            check_one_selector(selector, &mut hits);
        }
    }
    hits
}

/// Whether the blocks of an at-rule hold rules, as `@media`'s do; a rule's own (no at-rule) holds declarations.
fn holds_rules(at_rule: &str) -> bool {
    !(matches!(at_rule, "" | "@font-face" | "@property" | "@font-feature-values")
        || at_rule.ends_with("keyframes"))
}

fn check_one_selector(selector: &[Char], hits: &mut Vec<Hit>) {
    let mut rest = selector;
    while let Some((first, after)) = rest.split_first() {
        rest = match first.read {
            ':' => match name(after).1 {
                held if held.first().is_some_and(|c| c.read == '(') => past_brackets(held),
                after => after,
            },
            '[' => past_brackets(rest),
            '.' | '#' => {
                let (name, after) = name(after);
                if !name.is_empty() {
                    hits.push(Hit { line: first.line, token: format!("{}{name}", first.read) });
                }
                after
            }
            c if c.is_alphabetic() || matches!(c, '_' | '-') => {
                let (name, after) = name(rest);
                hits.push(Hit { line: first.line, token: name.to_ascii_lowercase() });
                after
            }
            _ => after,
        };
    }
}

/// The name `rest` begins with, as a template writes it (`sm:row` of `sm\\:row`), and what is after it.
fn name(rest: &[Char]) -> (String, &[Char]) {
    let ends = rest.iter().position(|c| !(c.read.is_alphanumeric() || matches!(c.read, '_' | '-')));
    let (name, after) = rest.split_at(ends.unwrap_or(rest.len()));
    (name.iter().map(|c| c.written).filter(|c| *c != '\\').collect(), after)
}

/// What is after the brackets `rest` begins with.
fn past_brackets(rest: &[Char]) -> &[Char] {
    bracketed(rest).map_or(&[], |(_, _, after)| after)
}
