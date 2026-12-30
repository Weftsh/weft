//! What `tools_lib_quotes.rs` reads by itself: the command so far, to know a keyword and what is run of a quoted text, the
//! beginning of a `${...}`, and the end of a here-document.

/// The command that is being read.
#[derive(Default)]
pub(super) struct Command {
    /// The word so far, without its quotes, and whether there is one: `""` is one too.
    pub(super) word: String,
    pub(super) in_a_word: bool,
    /// Whether a word that is no keyword stood in it.
    pub(super) named: bool,
    /// Whether a word of it is a shell, and whether what it is given in quotes is run.
    pub(super) shell: bool,
    pub(super) runs: bool,
}

impl Command {
    /// The word that ends here, and whether a command begins with it.
    pub(super) fn end_word(&mut self) -> Option<(String, bool)> {
        const BEFORE_A_COMMAND: [&str; 10] =
            ["{", "!", "do", "if", "then", "elif", "else", "while", "until", "time"];
        if !std::mem::take(&mut self.in_a_word) {
            return None;
        }
        self.runs = self.runs_a_quote() || matches!(self.word.as_str(), "eval" | "trap");
        self.shell |= is_shell(&self.word);
        let word = std::mem::take(&mut self.word);
        let begins = !self.named;
        self.named |= !BEFORE_A_COMMAND.contains(&word.as_str());
        Some((word, begins))
    }

    /// Whether a quoted text that comes next is run: `eval` and `trap` run each, and a shell what comes behind its `-c`.
    pub(super) fn runs_a_quote(&self) -> bool {
        let is_option = self.word.starts_with("--c")
            || self.word.starts_with('-') && !self.word.starts_with("--") && self.word.contains('c');
        self.runs || self.shell && is_option
    }
}

/// Whether `word` names what runs a command line behind its `-c`. A variable may (`"$BASH"`).
fn is_shell(word: &str) -> bool {
    const SHELLS: [&str; 10] =
        ["sh", "bash", "dash", "ash", "zsh", "ksh", "su", "runuser", "script", "flock"];
    let name = word.rsplit('/').next().unwrap_or_default();
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-'));
    word.starts_with('$') || SHELLS.contains(&name)
}

/// Whether the `${...}` that `text` begins with cuts or replaces: `#`, `%`, `/`, `^` or `,` stands behind the name.
pub(super) fn cuts(text: &str) -> bool {
    let name = text.trim_start_matches(['$', '{', '!']);
    let after = name.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let after = if after.len() == name.len() { after.get(1..).unwrap_or_default() } else { after };
    let after =
        after.strip_prefix('[').and_then(|item| item.split_once(']')).map_or(after, |(_, after)| after);
    after.starts_with(['#', '%', '/', '^', ','])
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
