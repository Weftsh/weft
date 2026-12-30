//! `page.getByRole("status")` in an area of the walk: it finds what the UI SDK announces to a screen reader too, for as
//! long as it is said, so a step that asks for one line now and then meets two (heavy run 52771290048). One inside a form
//! or a dialog is asked of that, and passes.

use super::projects::literal;

/// Whether `code`, an area's text without its comments, asks a page itself for a status line. A page is what is called
/// `page`, and what `person()` gave.
pub(super) fn asks_the_whole_page(code: &str) -> bool {
    code.match_indices("getByRole").any(|(at, called)| {
        let (before, rest) = code.split_at(at);
        let role = rest.strip_prefix(called).and_then(|rest| rest.trim_start().strip_prefix('('));
        let role = role.and_then(|role| role.split([',', ')']).next()).and_then(literal);
        let asked = before.trim_end().strip_suffix('.').map(|before| last_name(before.trim_end()));
        role == Some("status") && asked.is_some_and(|name| name == "page" || is_given_a_page(code, name))
    })
}

/// Whether `name` is what a `person()` was given to.
fn is_given_a_page(code: &str, name: &str) -> bool {
    !name.is_empty()
        && code.match_indices("await person(").any(|(at, _)| {
            let (before, _) = code.split_at(at);
            before.trim_end().strip_suffix('=').is_some_and(|before| last_name(before.trim_end()) == name)
        })
}

/// The name that `text` ends with; empty where it ends with something else.
fn last_name(text: &str) -> &str {
    text.rsplit(|c: char| !(c.is_alphanumeric() || "_$".contains(c))).next().unwrap_or_default()
}
