//! What of a whole script is code, and what is only text: in quotes, in a `${...}`, in a here-document, in a comment. The
//! checks beside this one look for words and brackets, and each took some for syntax that are none (#2424).
//! `shell_commands.rs` splits one line into its commands; here a quote may go on over lines, and every place in the text
//! stays where it was.
//!
//! What stands in quotes or in a `${...}` is text only where a command is given it that does no more than say it or look
//! for it (`ONLY_SAY`: `echo`, `grep`, `[`). Everywhere else it is code, whatever the quotes are: any other command may run
//! it, as `sh -c`, `eval`, `trap` and `ssh` do, and a variable may be run later. So a command that nobody thought of here is
//! refused too often, never too seldom. What a `$(...)` in such a text runs is code as well.
//!
//! And it is text only where the shell keeps nothing of it to run later. So what a `${a:=...}`, a `printf -v a` and a list
//! (`a=(echo '...')`) put in a variable is code too. What was said and then comes back is not followed: by a pipe or a file
//! (`echo '...' | sh`, `echo '...' >hook`), by a `$(...)` or `<(...)` (`sh -c "$(echo '...')"`), by a variable that bash
//! sets by itself (`$_`, `BASH_REMATCH`), or by a function of the script that has a name of `ONLY_SAY` and runs its words.
//!
//! A script that it cannot read to its end, where a quote or a bracket is left over, it gives back as it was, without its
//! comments: a check then says too much, which somebody sees, never too little.

#[path = "tools_lib_quotes_parts.rs"]
mod parts;

use parts::{Command, cuts, document_end, may_keep, without_comments};

/// What was opened and is not closed yet.
#[derive(Clone, Copy, PartialEq)]
enum Open {
    /// `'...'`, and what it is, as with the next three.
    Single(Kind),
    /// `$'...'`, in which a `\` counts.
    Escaping(Kind),
    Double(Kind),
    /// `${...}`, and whether it cuts or replaces: a `'` in it is then a quote in double quotes too.
    Braces(Kind, bool),
    /// `(...)` and `$(...)`, and whether the command goes on behind it, as behind the second and `<(...)`.
    Brackets(bool),
    /// `a=(...)`, whose lines are words and no commands.
    List,
    /// `((...))`, in which `<<` begins no here-document. Each of its two brackets is one.
    Sum,
    Backticks,
    /// From `case` to `esac`, where a `)` stands behind each pattern.
    Case,
}

impl Open {
    /// What stands in it, if it is part of a word whatever it is.
    fn in_a_word(self) -> Option<Kind> {
        match self {
            Self::Single(kind) | Self::Escaping(kind) | Self::Double(kind) | Self::Braces(kind, _) => {
                Some(kind)
            }
            Self::Brackets(_) | Self::List | Self::Sum | Self::Backticks | Self::Case => None,
        }
    }
}

/// What a piece of a script is.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Code,
    Text,
    Comment,
}

/// A script without its comments, and what is code in it, both as long as the script itself.
pub(super) struct Script {
    pub(super) bare: String,
    /// It has `_` for all that is only text in quotes or in a `${...}`. A here-document stays, as it may be a script. For the
    /// `\n` and `\t` of a `$'...'` that is code it has what they are to a shell: the end of a command, and a blank.
    pub(super) code: String,
}

pub(super) fn read(text: &str) -> Script {
    let mut reader = Reader::new(text, false);
    if reader.reads() {
        return Script { bare: reader.bare, code: reader.code };
    }
    let bare = without_comments(text);
    Script { code: bare.clone(), bare }
}

/// `text`, which begins behind the `do` of a loop, with each quoted text and each `${...}` in that loop made one word, by a
/// `_` for whatever would end it, and for all of a here-document. It ends with the `done` of that loop.
pub(super) fn words_of_loop(text: &str) -> String {
    let mut reader = Reader::new(text, true);
    if reader.reads() { reader.words } else { text.to_owned() }
}

/// Puts `taken` at the end of `out`, with as many `with` as it is long for each character that `blanks`.
fn blank(out: &mut String, taken: &str, with: char, blanks: impl Fn(char) -> bool) {
    for c in taken.chars() {
        if blanks(c) {
            out.extend(std::iter::repeat_n(with, c.len_utf8()));
        } else {
            out.push(c);
        }
    }
}

struct Reader<'a> {
    rest: &'a str,
    before: char,
    open: Vec<Open>,
    /// The commands that wait for one in a `Brackets` or `Backticks` to end.
    outer: Vec<Command>,
    command: Command,
    /// What stands behind each `<<` whose here-document has not begun.
    documents: Vec<&'a str>,
    /// For who reads one loop: how many are open, itself included. Else nothing.
    loops: Option<usize>,
    /// Whether that loop came to its `done`.
    is_done: bool,
    /// Whether something stood where nothing this reads can have it.
    is_lost: bool,
    bare: String,
    code: String,
    words: String,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str, is_loop: bool) -> Self {
        let out = || String::with_capacity(text.len());
        Self {
            rest: text,
            before: '\n',
            open: Vec::new(),
            outer: Vec::new(),
            command: Command::default(),
            documents: Vec::new(),
            loops: is_loop.then_some(1),
            is_done: false,
            is_lost: false,
            bare: out(),
            code: out(),
            words: out(),
        }
    }

    /// Whether it could be read, up to its end or to that of its loop.
    fn reads(&mut self) -> bool {
        while !self.rest.is_empty() && !self.is_done && !self.is_lost {
            self.piece();
        }
        self.end_word(false);
        !self.is_lost && if self.loops.is_some() { self.is_done } else { self.open.is_empty() }
    }

    fn piece(&mut self) {
        let in_a_word = self.in_a_word();
        let (long, kind) = self.step(self.rest);
        if self.is_done {
            return;
        }
        let (taken, after) = self.rest.split_at_checked(long).unwrap_or((self.rest, ""));
        self.rest = after;
        self.before =
            if taken.starts_with('\\') { '\\' } else { taken.chars().next_back().unwrap_or_default() };
        if kind == Kind::Comment {
            blank(&mut self.bare, taken, ' ', |_| true);
            blank(&mut self.code, taken, ' ', |_| true);
        } else {
            self.bare.push_str(taken);
            match (kind, self.open.last(), taken) {
                (Kind::Code, Some(Open::Escaping(_)), "\\n") => self.code.push_str("; "),
                (Kind::Code, Some(Open::Escaping(_)), "\\t") => self.code.push_str("  "),
                (Kind::Code, ..) => self.code.push_str(taken),
                _ => blank(&mut self.code, taken, '_', |c| c != '\n'),
            }
        }
        if self.loops.is_some() {
            let in_a_word = in_a_word && self.in_a_word();
            let with = if in_a_word { '_' } else { ' ' };
            blank(&mut self.words, taken, with, |c| {
                kind == Kind::Comment || in_a_word && "()'\"`\\;&|<> \t\r\n".contains(c)
            });
        }
        if kind != Kind::Code || self.in_a_text() || self.open.last() == Some(&Open::Sum) {
            return;
        }
        if taken == "<<" {
            self.documents.push(after);
        } else if taken == "\n" {
            for document in std::mem::take(&mut self.documents) {
                let Some(end) = document_end(document, self.rest) else {
                    self.is_lost = true;
                    return;
                };
                let (body, after) = self.rest.split_at_checked(end).unwrap_or((self.rest, ""));
                let bare = without_comments(body);
                self.bare.push_str(&bare);
                self.code.push_str(&bare);
                blank(&mut self.words, body, '_', |c| c != '\n');
                self.rest = after;
            }
        }
    }

    /// Whether what comes next is part of a word whatever it is.
    fn in_a_word(&self) -> bool {
        self.open.iter().any(|open| open.in_a_word().is_some())
    }

    /// Whether what comes next stands in quotes or in a `${...}` itself, and not in a `$(...)` there.
    fn in_a_text(&self) -> bool {
        self.open.last().is_some_and(|open| open.in_a_word().is_some())
    }

    /// How much of `rest` to take at once, and what it is.
    fn step(&mut self, rest: &str) -> (usize, Kind) {
        let c = rest.chars().next().unwrap_or_default();
        let now = self.open.last().copied();
        let is_text = self.in_a_text();
        let kind = now.and_then(Open::in_a_word).unwrap_or(Kind::Code);
        // These open and close nothing.
        let ends_it = |byte: u8| match byte {
            b'"' | b'\'' | b'\\' | b'$' | b'`' | b'}' => true,
            b' ' | b'\t'..=b'\r' | b';' | b'&' | b'|' | b'(' | b')' | b'<' | b'>' | b'#' => !is_text,
            _ => false,
        };
        let plain = rest.bytes().position(ends_it).unwrap_or(rest.len());
        if plain > 0 {
            self.add(rest.get(..plain).unwrap_or_default());
            return (plain, kind);
        }
        let long = c.len_utf8();
        let closes = match now {
            Some(Open::Single(_) | Open::Escaping(_)) => c == '\'',
            Some(Open::Double(_)) => c == '"',
            Some(Open::Braces(..)) => c == '}',
            _ => false,
        };
        if closes {
            self.open.pop();
            return (long, Kind::Code);
        }
        if c == '\\' && !matches!(now, Some(Open::Single(_))) {
            let next = rest.chars().nth(1);
            if next != Some('\n') {
                self.add(next.map_or("", |next| rest.get(1..=next.len_utf8()).unwrap_or_default()));
            }
            return (long + next.map_or(0, char::len_utf8), kind);
        }
        if matches!(now, Some(Open::Single(_) | Open::Escaping(_))) {
            self.add(rest.get(..long).unwrap_or_default());
            return (long, kind);
        }
        if let Some(long) = self.open_word(c, rest, now) {
            return (long, Kind::Code);
        }
        match now {
            Some(Open::Double(_) | Open::Braces(..)) => {
                self.add(rest.get(..long).unwrap_or_default());
                (long, kind)
            }
            Some(Open::Sum) => (self.sum(c, rest), kind),
            _ => self.syntax(c, rest),
        }
    }

    /// Opens what is part of a word and may stand in quotes too, and says how long its beginning is.
    fn open_word(&mut self, c: char, rest: &str, now: Option<Open>) -> Option<usize> {
        // The loop may stand in quotes itself, which end behind it.
        if self.open.is_empty() && "\"'".contains(c) && self.command.word == "done" {
            self.end_word(false);
        }
        // In double quotes a `'` is one like any other, and mostly in a `${...}` there too.
        let outer = self.open.iter().rev().find(|open| !matches!(open, Open::Braces(..)));
        let in_double = matches!(outer, Some(Open::Double(_)));
        let is_quote = !in_double || matches!(now, Some(Open::Braces(_, true)));
        let mut around = self.open.iter().rev().map_while(|open| open.in_a_word());
        let is_said = self.command.only_says && !around.any(|kind| kind == Kind::Code);
        let kind = if is_said && !(c == '$' && may_keep(rest)) { Kind::Text } else { Kind::Code };
        let (opens, long) = match c {
            '$' if rest.starts_with("$((") => {
                self.open.push(Open::Sum);
                (Open::Sum, 3)
            }
            '$' if rest.starts_with("$(") => (Open::Brackets(true), 2),
            '$' if rest.starts_with("${") => (Open::Braces(kind, cuts(rest)), 2),
            '$' if rest.starts_with("$'") && is_quote => (Open::Escaping(kind), 2),
            '`' if !self.open.contains(&Open::Backticks) => (Open::Backticks, 1),
            '"' => (Open::Double(kind), 1),
            '\'' if is_quote => (Open::Single(kind), 1),
            _ => return None,
        };
        self.command.in_a_word = true;
        if "$`".contains(c) {
            self.command.word.push('$');
        }
        self.open.push(opens);
        if matches!(opens, Open::Brackets(_) | Open::Backticks) {
            self.outer.push(std::mem::take(&mut self.command));
        }
        Some(long)
    }

    /// A character between the brackets of a `((...))`. What closes the first of them without the second was two brackets.
    fn sum(&mut self, c: char, rest: &str) -> usize {
        if c == '(' {
            self.open.push(Open::Sum);
        } else if c == ')' {
            self.open.pop();
            let left = self.open.iter().rev().take_while(|open| **open == Open::Sum).count();
            self.is_lost |= left == 1 && !rest.starts_with("))");
        }
        1
    }

    /// A character where commands stand, that is part of no quoted text.
    fn syntax(&mut self, c: char, rest: &str) -> (usize, Kind) {
        if c == '#' && !self.command.in_a_word {
            // A backtick ends a comment too.
            let in_ticks = self.open.contains(&Open::Backticks);
            let end = rest.find(|c| c == '\n' || in_ticks && c == '`').unwrap_or(rest.len());
            return (end, Kind::Comment);
        }
        if c.is_whitespace() || ";&|()<>`".contains(c) {
            self.end_word(c.is_whitespace());
        }
        // The word may have closed a `case`.
        let now = self.open.last().copied();
        match c {
            // A `&` may be part of a redirection.
            '&' if rest.starts_with("&>") || matches!(self.before, '<' | '>') => {}
            '\n' if now == Some(Open::List) => {}
            '\n' | ';' | '&' | '|' => self.command = Command::default(),
            '(' if rest.starts_with("((") => self.open.push(Open::Sum),
            '(' if self.before == '=' => {
                self.open.push(Open::List);
                self.outer.push(std::mem::replace(&mut self.command, Command::of_a_list()));
            }
            '(' => {
                let goes_on = matches!(self.before, '<' | '>');
                self.command.in_a_word = goes_on;
                self.open.push(Open::Brackets(goes_on));
                self.outer.push(std::mem::take(&mut self.command));
            }
            ')' => match now {
                Some(open @ (Open::Brackets(_) | Open::List)) => {
                    let goes_on = open == Open::Brackets(true);
                    self.open.pop();
                    let outer = self.outer.pop().unwrap_or_default();
                    // Whether that is a comment is not the same behind `f()` and behind `a=()`.
                    self.is_lost |= !goes_on && outer.named && rest.starts_with(")#");
                    self.command = if goes_on { outer } else { Command::default() };
                }
                Some(Open::Case) => self.command = Command::default(),
                _ => self.is_lost = !self.is_done,
            },
            '`' if now == Some(Open::Backticks) => {
                self.open.pop();
                self.command = self.outer.pop().unwrap_or_default();
            }
            '`' => self.is_lost = !self.is_done,
            '<' | '>' => {
                self.command.redirects = true;
                let long =
                    ["<<<", "<<"].iter().find(|begins| rest.starts_with(**begins)).map_or(1, |it| it.len());
                return (long, Kind::Code);
            }
            ' ' => return (rest.len() - rest.trim_start_matches(' ').len(), Kind::Code),
            _ if c.is_whitespace() => {}
            _ => self.add(rest.get(..c.len_utf8()).unwrap_or_default()),
        }
        (c.len_utf8(), Kind::Code)
    }

    fn add(&mut self, part: &str) {
        self.command.in_a_word = true;
        self.command.word.push_str(part);
    }

    /// Ends the word so far, if there is one, and notes what it opens or closes.
    fn end_word(&mut self, before_a_blank: bool) {
        let Some((word, begins)) = self.command.end_word() else { return };
        match word.as_str() {
            "case" if begins && before_a_blank => self.open.push(Open::Case),
            "esac" if begins && self.open.pop() != Some(Open::Case) => self.is_lost = true,
            "do" | "done" if begins && self.open.is_empty() => {
                self.loops =
                    self.loops.map(|loops| if word == "do" { loops + 1 } else { loops.saturating_sub(1) });
                self.is_done = self.loops == Some(0);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "tools_lib_quotes_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "tools_lib_quotes_bash_tests.rs"]
mod bash_tests;
