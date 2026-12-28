//! Static gate: every workflow and action of ours is in the one layout that the checks beside this one read, line by
//! line. GitHub reads YAML in many more, and what stood in one of those was passed over without a word (#1802). So this
//! says what is allowed, not what is forbidden: whoever needs more teaches the readers and this file in one change.

use std::io::ErrorKind;
use std::path::Path;

use granit_parser::{BlockScalarSyntax, Event, Marker, Parser, ScalarStyle, Span, StructureStyle};

const WHY: &str = "The checks of workflows and actions read one layout, and would pass over this one \
                   (xtask/src/workflows_layout.rs)";
const DOCUMENT: &str =
    "write one document, with its keys at the start of their lines and no `---`, `...` or `%` line";
const KEY: &str =
    "write a key without quotes, in letters, digits, `-`, `_` and `.`, with its `:` right behind it";
const VALUE: &str = "write a text, a list in brackets, `{}`, `|` or `>` on the line of its key, one space behind the \
                     `:`, and nothing behind the `:` of a key with more keys or a list below it";
const NO_BRACES: &str = "write a key a line, two columns deeper, and no braces but `{}` for nothing";
const ITEM: &str = "write a text of one line or a first key right behind its `- `, the `- ` two columns deeper than the \
                    list's key, and no list in a list";
const BRACKETS: &str = "write a list in brackets on one line, with only texts in it, or an item a line";
const TEXT: &str = "write a text that ends on that line, and where it is in quotes, with no escape in it";
const LINES: &str = "write a text over several lines with `|` under `run`, `path` or `sparse-checkout`, or with `>` \
                     under `if`, `name`, `group` or a name in an `env`; `|-` and `>-` are the same, and one in an \
                     `env` that reads `secrets` stands on one line";
const PLAIN_LINES: &str = "write a text over several lines, but for the script of a `run`, with no `:` and no `#` in it: \
                           the checks take its lines for keys and comments";
/// What the readers of steps take for a step's own key, however deep it stands.
const OF_A_STEP: &[&str] = &["continue-on-error", "env", "run", "uses", "with", "working-directory"];

/// The line of what is laid out in another way, and how to write it.
type Refusal = (usize, String);
type Held<T = ()> = Result<T, Refusal>;

pub(crate) fn laid_out_otherwise(root: &Path, files: &[String]) -> Vec<String> {
    let found =
        files.iter().filter(|file| super::holds_steps(file)).filter_map(
            |file| match std::fs::read_to_string(root.join(file)) {
                Ok(text) => refused(file, &text),
                Err(error) if error.kind() == ErrorKind::NotFound => None,
                Err(error) => Some(format!("{file} cannot be read: {error}")),
            },
        );
    found.collect()
}

/// The first thing in `text` that is laid out in another way.
fn refused(file: &str, text: &str) -> Option<String> {
    let (line, how) = read(text).err()?;
    Some(format!("{file}:{line}: {how}. {WHY}"))
}

fn no<T>(line: usize, how: &str) -> Held<T> {
    Err((line, how.to_owned()))
}

fn read(text: &str) -> Held {
    // Some of these end a line, or are a space, for one reader of YAML and not for another.
    let odd =
        |c: char| c == '\u{feff}' || (!matches!(c, ' ' | '\n') && (c.is_control() || c.is_whitespace()));
    if let Some((line, _)) = (1..).zip(text.split('\n')).find(|(_, line)| line.contains(odd)) {
        return no(
            line,
            "write spaces and plain line ends: no tab, carriage return, byte order mark or the like",
        );
    }
    let mut events = Vec::new();
    for event in Parser::new_from_str(text) {
        let (event, span) = event.map_err(|error| {
            (error.marker().line(), format!("this cannot be read as YAML: {}", error.info()))
        })?;
        match event {
            Event::Comment { .. } if !may_stand(before(text, span.start)) => {
                return no(
                    span.start.line(),
                    "give a comment a line to itself, but for the version behind a `uses:`",
                );
            }
            Event::Comment { .. } => {}
            _ => events.push((event, span)),
        }
    }
    Reader { text, events: events.into_iter() }.document()
}

/// Whether a comment may stand behind `before` on its line.
fn may_stand(before: &str) -> bool {
    let before = before.trim();
    let used = before.strip_prefix("- ").unwrap_or(before).strip_prefix("uses: ");
    before.is_empty() || used.is_some()
}

/// What stands before `at` on its line.
fn before(text: &str, at: Marker) -> &str {
    let before = at.byte_offset().and_then(|at| text.get(..at)).unwrap_or_default();
    before.rsplit('\n').next().unwrap_or_default()
}

/// What stands from `at` to the end of its line.
fn behind(text: &str, at: Marker) -> &str {
    let behind = at.byte_offset().and_then(|at| text.get(at..)).unwrap_or_default();
    behind.split('\n').next().unwrap_or_default()
}

struct Reader<'yaml> {
    text: &'yaml str,
    events: std::vec::IntoIter<(Event<'yaml>, Span)>,
}

impl<'yaml> Reader<'yaml> {
    fn document(&mut self) -> Held {
        match self.next()? {
            (Event::MappingStart { style: StructureStyle::Block, .. }, _) => {
                self.keys(String::new(), 0, "")?;
            }
            (_, span) => return no(span.start.line(), DOCUMENT),
        }
        match self.next()? {
            (Event::StreamEnd { .. }, _) => Ok(()),
            (_, span) => no(span.start.line(), DOCUMENT),
        }
    }

    /// The next thing in the file, which has no name for another place and no type written before it.
    fn next(&mut self) -> Held<(Event<'yaml>, Span)> {
        let Some((event, span)) = self.events.next() else { return no(1, DOCUMENT) };
        let named = match &event {
            Event::StreamStart { .. }
            | Event::DocumentStart { explicit: false, .. }
            | Event::DocumentEnd { explicit: false, .. } => return self.next(),
            Event::DocumentStart { .. } | Event::DocumentEnd { .. } => {
                return no(span.start.line(), DOCUMENT);
            }
            Event::Scalar { anchor_id, tag, .. }
            | Event::SequenceStart { anchor_id, tag, .. }
            | Event::MappingStart { anchor_id, tag, .. } => *anchor_id != 0 || tag.is_some(),
            Event::Alias { .. } => true,
            _ => false,
        };
        if named {
            return no(
                span.start.line(),
                "write it out where it is used: no anchor (`&`), alias (`*`) or tag (`!`)",
            );
        }
        Ok((event, span))
    }

    /// The keys at `column` of the mapping under the key `owner`. Before the first on its line stands `lead`.
    fn keys(&mut self, mut lead: String, column: usize, owner: &str) -> Held {
        loop {
            let (event, span) = self.next()?;
            let line = span.start.line();
            let key = match &event {
                Event::MappingEnd { .. } => return Ok(()),
                Event::Scalar { value, style: ScalarStyle::Plain { implicit: false, .. }, .. } => value,
                _ => return no(line, KEY),
            };
            let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
            let rest = behind(self.text, span.end).strip_prefix(':').filter(|_| key.chars().all(is_name));
            let Some(rest) = rest else { return no(line, KEY) };
            if before(self.text, span.start) != lead {
                let item = if lead.ends_with("- ") { ", right behind its `- `" } else { "" };
                return no(
                    line,
                    &format!("`{key}` stands in another column: write it behind {column} columns{item}"),
                );
            }
            if ["env", "with"].contains(&owner) && OF_A_STEP.contains(&key.as_ref()) {
                return no(
                    line,
                    &format!(
                        "give `{key}` under `{owner}` another name: the checks take it for the step's own"
                    ),
                );
            }
            self.value(line, key, owner, rest.is_empty(), &format!("{lead}{key}: "), column + 2)?;
            lead = " ".repeat(column);
        }
    }

    /// What stands under `key`, on its line behind `lead` or, where the key `ends` its line, below it at `column`.
    fn value(&mut self, line: usize, key: &str, owner: &str, ends: bool, lead: &str, column: usize) -> Held {
        let (event, span) = self.next().map_err(|(_, how)| (line, how))?;
        let beside = before(self.text, span.start) == lead;
        match event {
            Event::Scalar { style: ScalarStyle::Plain { implicit: true, .. }, .. } if ends => Ok(()),
            Event::Scalar {
                value,
                style: ScalarStyle::Literal { syntax, .. } | ScalarStyle::Folded { syntax, .. },
                ..
            } => {
                let Some((above, sign)) = self.at_sign(syntax, span) else { return no(line, LINES) };
                if above.rsplit('\n').next() != Some(lead) {
                    return no(line, VALUE);
                }
                let in_env = owner == "env";
                let fits = match sign.split('\n').next().unwrap_or_default().trim_end() {
                    "|" | "|-" => !in_env && ["run", "path", "sparse-checkout"].contains(&key),
                    ">" | ">-" if in_env => !value.to_ascii_lowercase().contains("secrets"),
                    ">" | ">-" => ["if", "name", "group"].contains(&key),
                    _ => false,
                };
                if !fits {
                    return no(line, LINES);
                }
                // The readers know a script's lines for what they are, and no other text's.
                if key != "run" && value.contains([':', '#']) { no(line, PLAIN_LINES) } else { Ok(()) }
            }
            Event::Scalar { .. } if beside => self.ends_there(line, span),
            Event::SequenceStart { style: StructureStyle::Flow, .. } if beside => self.brackets(line),
            Event::SequenceStart { style: StructureStyle::Block, .. } if ends => self.items(column),
            Event::MappingStart { style: StructureStyle::Block, .. } if ends => {
                self.keys(" ".repeat(column), column, key)
            }
            Event::MappingStart { style: StructureStyle::Flow, .. } => {
                match behind(self.text, span.start).trim_end() {
                    "{}" if beside => self.next().map(|_| ()),
                    "{}" => no(line, VALUE),
                    _ => no(line, NO_BRACES),
                }
            }
            _ => no(line, VALUE),
        }
    }

    /// The items of a list, each behind a `- ` at `column`.
    fn items(&mut self, column: usize) -> Held {
        let lead = format!("{}- ", " ".repeat(column));
        loop {
            let (event, span) = self.next()?;
            let line = span.start.line();
            match event {
                Event::SequenceEnd { .. } => return Ok(()),
                Event::MappingStart { style: StructureStyle::Block, .. } => {
                    self.keys(lead.clone(), column + 2, "")?;
                }
                Event::MappingStart { .. } => return no(line, NO_BRACES),
                Event::Scalar {
                    style: ScalarStyle::Literal { syntax, .. } | ScalarStyle::Folded { syntax, .. },
                    ..
                } => {
                    let above = self.at_sign(syntax, span).map_or("", |(above, _)| above);
                    return no(above.split('\n').count(), ITEM);
                }
                Event::Scalar { .. } if before(self.text, span.start) == lead => {
                    self.ends_there(line, span)?;
                }
                _ => return no(line, ITEM),
            }
        }
    }

    /// The texts of a list in brackets that began on `line`.
    fn brackets(&mut self, line: usize) -> Held {
        loop {
            match self.next()? {
                (Event::SequenceEnd { .. }, span) if span.end.line() == line => return Ok(()),
                (Event::Scalar { .. }, span) if span.start.line() == line => self.ends_there(line, span)?,
                _ => return no(line, BRACKETS),
            }
        }
    }

    /// The file before and from the `|` or `>` of a text: the parser begins such a text on the line below.
    fn at_sign(&self, syntax: Option<BlockScalarSyntax>, span: Span) -> Option<(&'yaml str, &'yaml str)> {
        let back = usize::try_from(syntax?.header_bytes_before_span).ok()?;
        self.text.split_at_checked(span.start.byte_offset()?.checked_sub(back)?)
    }

    /// Whether a text ends on `line`, as it stands there: the readers take off its quotes and no more.
    fn ends_there(&self, line: usize, span: Span) -> Held {
        let text = span.slice(self.text).unwrap_or_default();
        let inner = text.get(1..text.len().saturating_sub(1)).unwrap_or_default();
        let escapes = (text.starts_with('"') && inner.contains('\\'))
            || (text.starts_with('\'') && inner.contains("''"));
        if span.end.line() == line && !escapes { Ok(()) } else { no(line, TEXT) }
    }
}

#[cfg(test)]
#[path = "workflows_layout_tests.rs"]
mod tests;
