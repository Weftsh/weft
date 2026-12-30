//! What `tools_lib_quotes.rs` reads by itself: the command so far, to know a keyword and whether a quoted text is only
//! text, the beginning of a `${...}`, the end of a here-document, and a script that is to be given back.

use crate::scan::strip_hash_comments;

/// The command that is being read.
#[derive(Default)]
pub(super) struct Command {
    /// The word so far, without its quotes, and whether there is one: `""` is one too.
    pub(super) word: String,
    pub(super) in_a_word: bool,
    /// Whether a word that is no keyword stood in it.
    pub(super) named: bool,
    /// Whether a `<` or `>` stood right before the word: it names a file.
    pub(super) redirects: bool,
    /// Whether the word came that says what is run, and whether that is one of `ONLY_SAY`.
    knows_its_program: bool,
    pub(super) only_says: bool,
    /// Whether it is `printf`, which has a `-v`.
    prints: bool,
}

/// What runs nothing of what it is given, but says it or looks for it. The last four are functions of our own scripts.
/// Nothing that may run a part of it belongs here: what stands in quotes behind these goes unseen.
const ONLY_SAY: [&str; 12] =
    ["echo", "printf", "grep", "egrep", "[", "[[", "test", ":", "say", "fail", "die", "refuse"];

impl Command {
    /// The words of a `a=(...)`: none of them is a program that only says the others.
    pub(super) fn of_a_list() -> Self {
        Self { named: true, knows_its_program: true, ..Self::default() }
    }

    /// The word that ends here, and whether a command begins with it.
    pub(super) fn end_word(&mut self) -> Option<(String, bool)> {
        const BEFORE_A_COMMAND: [&str; 10] =
            ["{", "!", "do", "if", "then", "elif", "else", "while", "until", "time"];
        if !std::mem::take(&mut self.in_a_word) {
            return None;
        }
        let word = std::mem::take(&mut self.word);
        let begins = !self.named;
        let is_keyword = BEFORE_A_COMMAND.contains(&word.as_str());
        self.named |= !is_keyword;
        // Before the program's name stand what it reads and writes (`2>&1`) and its variables (`LC_ALL=C`).
        let is_number = word.bytes().all(|byte| byte.is_ascii_digit());
        let is_file = std::mem::take(&mut self.redirects);
        let is_before = is_keyword || is_file || is_number || word.contains('=');
        if !self.knows_its_program && !is_before {
            self.knows_its_program = true;
            self.only_says = ONLY_SAY.contains(&word.as_str());
            self.prints = word == "printf";
        } else if self.prints && word.starts_with(['-', '$']) {
            // It is a `-v`, or may be one, and what follows may go into a variable.
            self.only_says = false;
        }
        Some((word, begins))
    }
}

/// Whether the `${...}` that `text` begins with cuts or replaces: `#`, `%`, `/`, `^` or `,` stands behind the name.
pub(super) fn cuts(text: &str) -> bool {
    behind_the_name(text).1.starts_with(['#', '%', '/', '^', ','])
}

/// Whether what stands in the `${...}` that `text` begins with may stay in a variable, as in `${a:=b}`.
pub(super) fn may_keep(text: &str) -> bool {
    let (item, after) = behind_the_name(text);
    // Where a `]` may stand in the item itself, what comes behind the first says nothing.
    let is_plain = !item.contains(['[', '{', '(', '`', '"', '\'', '\\']);
    text.starts_with("${") && (!is_plain || after.starts_with('=') || after.starts_with(":="))
}

/// The item in the `${...}` that `text` begins with, as the `1` of `${a[1]}`, and what stands behind it and the name.
fn behind_the_name(text: &str) -> (&str, &str) {
    let name = text.trim_start_matches(['$', '{', '!']);
    let after = name.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let after = if after.len() == name.len() { after.get(1..).unwrap_or_default() } else { after };
    after.strip_prefix('[').and_then(|item| item.split_once(']')).unwrap_or(("", after))
}

/// `text` with blanks for its comments, as `strip_hash_comments` finds them.
pub(super) fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let kept = strip_hash_comments(text);
    let mut kept = kept.split('\n');
    for line in text.split_inclusive('\n') {
        let (line, end) = line.strip_suffix('\n').map_or((line, ""), |line| (line, "\n"));
        let kept = kept.next().unwrap_or_default();
        out.push_str(kept);
        out.extend(std::iter::repeat_n(' ', line.len().saturating_sub(kept.len())));
        out.push_str(end);
    }
    out
}

/// Where in `rest` the here-document ends whose `<<` stood before `from`, if anything ends it.
pub(super) fn document_end(from: &str, rest: &str) -> Option<usize> {
    let (from, tabs) = from.strip_prefix('-').map_or((from, false), |from| (from, true));
    let (mut end, mut quote) = (String::new(), None);
    for c in from.trim_start_matches([' ', '\t']).chars() {
        match c {
            _ if quote == Some(c) => quote = None,
            '"' | '\'' if quote.is_none() => quote = Some(c),
            '\\' if quote.is_none() => {}
            _ if c == '\n' || quote.is_none() && " \t\r;|&()<>`".contains(c) => break,
            _ => end.push(c),
        }
    }
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        at += line.len();
        let line = line.trim_end_matches('\n');
        if !end.is_empty() && end == if tabs { line.trim_start_matches('\t') } else { line } {
            return Some(at);
        }
    }
    None
}
