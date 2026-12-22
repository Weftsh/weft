//! GitHub's Markdown, made only of Weft's own words and of code spans. What a server reports, a repository says or a
//! branch is called goes out under Weft's name on a pull request, so none of it may become a link, an image, a mention
//! or markup: there is no way in for a string but `Markdown::code`.

use std::fmt;

use crate::{ProjectId, ProjectSlug};

/// The most a value from elsewhere shows, in characters: a comment is read at a glance, and GitHub takes 65,536.
const MOST_CODE: usize = 500;

/// Markdown nobody but Weft wrote.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Markdown(String);

impl Markdown {
    /// Weft's own words, markup and all.
    #[must_use]
    pub fn says(mut self, words: &'static str) -> Self {
        self.0.push_str(words);
        self
    }

    /// More Markdown after this.
    #[must_use]
    pub fn then(mut self, more: &Self) -> Self {
        self.0.push_str(&more.0);
        self
    }

    /// A value from anywhere, shown as it is and never read as markup: a code span whose fence is longer than any run of
    /// backticks in it, on one line, cut at `MOST_CODE` characters.
    #[must_use]
    pub fn code(mut self, value: &str) -> Self {
        let mut line = String::new();
        for word in value.split(|c: char| c.is_whitespace() || unseen(c)).filter(|word| !word.is_empty()) {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if line.chars().count() > MOST_CODE {
            line = line.chars().take(MOST_CODE).collect();
            line.push('…');
        }
        if line.is_empty() {
            line.push(' ');
        }
        // A comment is found again by the HTML comment it starts with (`CommentMarker`), so no value may hold one.
        let line = line.replace("<!--", "<! --");
        let fence = "`".repeat(longest_run(&line, '`') + 1);
        // A backtick at either end would join the fence.
        let pad = if line.starts_with('`') || line.ends_with('`') { " " } else { "" };
        self.0.push_str(&fence);
        self.0.push_str(pad);
        self.0.push_str(&line);
        self.0.push_str(pad);
        self.0.push_str(&fence);
        self
    }

    /// A table of one row, each value under its head. The one way to write a table: a `|` in a value would end its cell,
    /// inside a code span too, so it is escaped here, and only here, as on a line of text the backslash would show.
    #[must_use]
    pub fn table(mut self, columns: &[(&'static str, Self)]) -> Self {
        let row = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
        self.0.push_str(&row(columns.iter().map(|(head, _)| (*head).to_owned()).collect()));
        self.0.push_str(&row(columns.iter().map(|_| "---".to_owned()).collect()));
        self.0.push_str(&row(columns.iter().map(|(_, value)| in_a_cell(&value.0)).collect()));
        self
    }

    /// A project's name: letters, digits and hyphens, none of them markup.
    #[must_use]
    pub fn project(mut self, name: &ProjectSlug) -> Self {
        self.0.push_str(name.as_str());
        self
    }

    /// A number, in digits.
    #[must_use]
    pub fn figure(mut self, figure: u64) -> Self {
        self.0.push_str(&figure.to_string());
        self
    }

    /// An address Weft made, for a link or on its own; one with anything in it but what a host, a path and a port are
    /// written in is shown as code, which no link takes.
    #[must_use]
    pub fn address(mut self, url: &str) -> Self {
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '.' | '-' | '_');
        if !url.is_empty() && url.chars().all(plain) {
            self.0.push_str(url);
            return self;
        }
        self.code(url)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Markdown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// How the comment Weft keeps on a pull request is found again: an HTML comment, which GitHub shows nobody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentMarker(String);

impl CommentMarker {
    /// The marker of `project`'s comment. By its id: a name is a team's own, so another team's project of the same name,
    /// on the same repository, would have its comment put in this one's place.
    pub fn of(name: &ProjectSlug, id: &ProjectId) -> Self {
        Self(format!("<!-- weft:preview {name} {id} -->"))
    }

    /// The marker of comments made before 21 December 2026, by the name alone.
    pub fn by_name(name: &ProjectSlug) -> Self {
        Self(format!("<!-- weft:preview {name} -->"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The comment Weft keeps on a pull request: one for a project, edited from then on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptComment {
    marker: CommentMarker,
    /// The marker it was kept under before, so that one is edited rather than another added.
    was: Option<CommentMarker>,
    body: String,
}

impl KeptComment {
    /// `words` under their marker.
    pub fn new(marker: CommentMarker, was: Option<CommentMarker>, words: &Markdown) -> Self {
        let body = format!("{}\n{words}", marker.as_str());
        Self { marker, was, body }
    }

    /// Whether `text` is this comment as it was last written.
    pub fn is_in(&self, text: &str) -> bool {
        text.contains(self.marker.as_str())
            || self.was.as_ref().is_some_and(|was| text.contains(was.as_str()))
    }

    pub fn body(&self) -> &str {
        &self.body
    }
}

/// `line` with its `|`s escaped, which a table reads as the end of a cell even inside a code span. A backslash of the
/// value's own before one would escape the escape, so a space keeps them apart.
fn in_a_cell(line: &str) -> String {
    let mut cell = String::with_capacity(line.len());
    let mut last = None;
    for c in line.chars() {
        if c == '|' {
            cell.push_str(if last == Some('\\') { " \\" } else { "\\" });
        }
        cell.push(c);
        last = Some(c);
    }
    cell
}

/// A control character, or one that turns the direction text reads in, which a code span does not stop.
fn unseen(c: char) -> bool {
    c.is_control() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn longest_run(text: &str, of: char) -> usize {
    text.split(|c| c != of).map(str::len).max().unwrap_or(0)
}

#[cfg(test)]
#[path = "markdown_tests.rs"]
mod tests;
