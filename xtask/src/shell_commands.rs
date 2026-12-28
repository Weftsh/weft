//! The commands on one line of shell, as bash splits them: quotes, separators and command substitution are read here
//! and nowhere else, so what asks about a command never looks at the characters around it (#1584).
//! One line at a time: a quote or a bracket still open at its end is closed there.

use std::iter::Peekable;
use std::str::Chars;

/// Words that stand before a command and are not one.
const INTROS: &[&str] = &["do", "then", "else", "elif", "if", "while", "until", "time", "!", "{"];

/// One command: its words without their quotes, and the commands that run inside it, which run first.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Command {
    words: Vec<String>,
    pub(crate) inside: Vec<Block>,
}

/// Commands in a shell of their own: what they define is gone after it.
#[derive(Debug, PartialEq)]
pub(crate) struct Block {
    pub(crate) opened: Opened,
    pub(crate) commands: Vec<Command>,
}

/// What opened a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Opened {
    Bracket,
    Dollar,
    Backtick,
}

impl Command {
    /// The command's name, past `do`, `then`, `!`, `{` and the like, and past `NAME=value`.
    pub(crate) fn name(&self) -> Option<&str> {
        self.own().next()
    }

    /// The first word after the name.
    pub(crate) fn argument(&self) -> Option<&str> {
        self.own().nth(1)
    }

    fn own(&self) -> impl Iterator<Item = &str> {
        self.words.iter().map(String::as_str).skip_while(|word| INTROS.contains(word) || assigns(word))
    }
}

fn assigns(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// The commands of `code`, a line without its comment, in the order they run.
pub(crate) fn commands(code: &str) -> Vec<Command> {
    list(&mut code.chars().peekable(), None)
}

/// The commands up to `close`, which is read too, or up to the end of the line.
fn list(chars: &mut Peekable<Chars<'_>>, close: Option<char>) -> Vec<Command> {
    let mut done = Vec::new();
    let mut now = Command::default();
    let mut word = None;
    while let Some(c) = chars.next() {
        if Some(c) == close {
            break;
        }
        match c {
            '\\' => word.get_or_insert_with(String::new).extend(chars.next()),
            '\'' => word.get_or_insert_with(String::new).extend(chars.by_ref().take_while(|c| *c != '\'')),
            '"' => double_quoted(chars, word.get_or_insert_with(String::new), &mut now),
            '`' | '$' if substitution(c, chars, &mut now) => {
                word.get_or_insert_with(String::new);
            }
            '(' if word.as_ref().is_some_and(|word| word.ends_with('=')) => {
                // `NAME=(…)` lists values: only what is substituted among them runs.
                let values = list(chars, Some(')'));
                now.inside.extend(values.into_iter().flat_map(|value| value.inside));
            }
            // `name()` defines a function: its body begins a command.
            '(' if word.is_some() && chars.next_if_eq(&')').is_some() => {
                word = None;
                now = Command::default();
            }
            '(' => now.inside.push(Block { opened: Opened::Bracket, commands: list(chars, Some(')')) }),
            // A `)` that closes nothing ends a pattern of `case`, which is no command.
            ')' => {
                word = None;
                now.words.clear();
            }
            '&' if word.as_ref().is_some_and(|word| word.ends_with('>')) => {
                word.iter_mut().for_each(|w| w.push(c));
            }
            ';' | '&' | '|' => {
                now.words.extend(word.take());
                done.push(std::mem::take(&mut now));
            }
            '<' | '>' => now.words.extend(word.replace(c.to_string())),
            _ if c.is_whitespace() => now.words.extend(word.take()),
            _ => word.get_or_insert_with(String::new).push(c),
        }
    }
    now.words.extend(word);
    done.push(now);
    done.retain(|command| *command != Command::default());
    done
}

/// Reads a double-quoted text into `word`, up to its closing quote: only substitutions run in it.
fn double_quoted(chars: &mut Peekable<Chars<'_>>, word: &mut String, now: &mut Command) {
    while let Some(c) = chars.next() {
        match c {
            '"' => return,
            '\\' => word.extend(chars.next()),
            '`' | '$' if substitution(c, chars, now) => {}
            _ => word.push(c),
        }
    }
}

/// Whether `c`, just read, opens a command substitution; its commands are then read into `now`.
fn substitution(c: char, chars: &mut Peekable<Chars<'_>>, now: &mut Command) -> bool {
    let (opened, close) = match c {
        '`' => (Opened::Backtick, '`'),
        '$' if chars.next_if_eq(&'(').is_some() => (Opened::Dollar, ')'),
        _ => return false,
    };
    now.inside.push(Block { opened, commands: list(chars, Some(close)) });
    true
}

#[cfg(test)]
#[path = "shell_commands_tests.rs"]
mod tests;
