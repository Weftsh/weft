//! The `weft` commands a text in Markdown shows, read as bash reads them: `shown_commands_bash_tests.rs` holds this
//! reader to bash itself, and lists what the two still read differently.

/// A command as a text shows it.
#[derive(Debug)]
pub(crate) struct Shown {
    pub(crate) line: usize,
    pub(crate) text: String,
    /// It stands in a fenced block, to be copied whole. In a sentence a command may be only named.
    pub(crate) fenced: bool,
    words: Vec<String>,
}

impl Shown {
    /// What a shell would hand the CLI, a value standing for each placeholder.
    pub(crate) fn words(&self) -> &[String] {
        &self.words
    }
}

/// One command of a line of shell, without the variables set for it (`NAME=value weft …`) and what it redirects.
#[derive(Default)]
struct Command {
    text: String,
    words: Vec<String>,
}

impl Command {
    /// Whether it runs `weft`, and does not only name the program.
    fn runs_weft(&self) -> bool {
        self.text != "weft" && self.words.first().is_some_and(|program| program == "weft")
    }
}

/// Reads one line of shell, a character at a time.
#[derive(Default)]
struct Reader<'a> {
    line: &'a str,
    done: Vec<Command>,
    /// The command it is in: where that begins, and its words so far.
    from: usize,
    words: Vec<String>,
    /// The word it is in, and where that begins.
    word: Option<String>,
    word_from: usize,
    /// The word sets a variable, or is where a redirection leads: no argument.
    sets: bool,
    target: bool,
}

impl Reader<'_> {
    fn put(&mut self, at: usize, read: &str) {
        if self.word.is_none() {
            self.word_from = at;
        }
        self.word.get_or_insert_default().push_str(read);
    }

    /// The word up to `at` as it is written, with its quotes: `"2"` is no number to a shell, and `"A"=` sets nothing.
    fn written(&self, at: usize) -> &str {
        self.word.as_ref().and_then(|_| self.line.get(self.word_from..at)).unwrap_or_default()
    }

    fn end_word(&mut self) {
        if let Some(word) = self.word.take() {
            let (sets, target) = (std::mem::take(&mut self.sets), std::mem::take(&mut self.target));
            self.words.extend((!sets && !target).then_some(word));
        }
    }

    fn end_command(&mut self, at: usize, next: usize) {
        self.end_word();
        let text = self.line.get(self.from..at).unwrap_or_default().trim().to_owned();
        let words = std::mem::take(&mut self.words);
        if !text.is_empty() {
            self.done.push(Command { text, words });
        }
        (self.from, self.target) = (next, false);
    }

    /// Whether the next line is still of the command that a backslash at `at` ends this one in, and that may be `weft`.
    /// Any other line is read by itself, so that nothing before a command hides it.
    fn goes_on(&self, at: usize, quoted: bool) -> bool {
        let begun = self.line.get(self.from..at).is_some_and(|text| !text.trim().is_empty());
        begun && (quoted || self.words.first().is_none_or(|program| program == "weft"))
    }
}

/// The commands on `line`, and whether the last goes on in the next line.
fn commands(line: &str) -> (Vec<Command>, bool) {
    let mut reader = Reader { line, ..Reader::default() };
    let (mut quote, mut goes_on) = (None, false);
    let mut rest = line.chars();
    loop {
        let at = line.len() - rest.as_str().len();
        let Some(c) = rest.next() else {
            reader.end_command(at, at);
            return (reader.done, goes_on);
        };
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (None | Some('"'), '\\') => match rest.next() {
                None => goes_on = reader.goes_on(at, quote.is_some()),
                Some(next) => {
                    let stays = quote.is_some() && !"$`\"\\".contains(next);
                    reader.put(at, if stays { "\\" } else { "" });
                    reader.put(at, next.encode_utf8(&mut [0; 4]));
                }
            },
            (None, '"' | '\'') => {
                quote = Some(c);
                reader.put(at, "");
            }
            // `$(cat <file> | head)`: a value too, and what is in it is no end of this command. A backslash may end the
            // line in it.
            (None | Some('"'), '$') if rest.as_str().starts_with('(') => {
                let mut open = 0;
                let end = rest.by_ref().find(|c| {
                    open += i32::from(*c == '(') - i32::from(*c == ')');
                    open == 0
                });
                if end.is_none() && line.ends_with('\\') {
                    goes_on = reader.goes_on(at, quote.is_some());
                }
                reader.put(at, "1");
            }
            (None | Some('"'), '`') => {
                // The next line by itself would begin with the end of this value, and that would hide what follows.
                goes_on = rest.by_ref().find(|c| *c == '`').is_none() && line.ends_with('\\');
                reader.put(at, "1");
            }
            // `<id>`, `<a preview's id>`: a number, which is a name too.
            (None, '<') if rest.as_str().starts_with(char::is_alphabetic) && rest.as_str().contains('>') => {
                rest.by_ref().find(|c| *c == '>');
                reader.put(at, "1");
            }
            // `> file`, `2>&1`, `&>file`: where output goes, and no argument. Nor is the number that touches it.
            (None, '>' | '<') | (None, '&') if c != '&' || rest.as_str().starts_with('>') => {
                let number = reader.written(at);
                if c != '&' && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) {
                    reader.word = None;
                }
                reader.end_word();
                reader.target = true;
                rest = rest.as_str().trim_start_matches(['>', '<', '&', '|']).chars();
            }
            // `(cd shop && weft deploy)`: commands as any other, in a shell of their own.
            (None, '(') if reader.word.is_none() && reader.words.is_empty() => reader.from = at + 1,
            (None, '|' | '&' | ';' | ')') => reader.end_command(at, at + 1),
            (None, '#') if reader.word.is_none() => {
                reader.end_command(at, line.len());
                return (reader.done, false);
            }
            (None, _) if c.is_whitespace() => reader.end_word(),
            (None, '=') if reader.words.is_empty() && !reader.target && is_a_name(reader.written(at)) => {
                reader.sets = true;
                reader.put(at, "=");
            }
            // `[--user deploy]`: a part that may be left out.
            (None, '[') if reader.word.is_none() => {}
            (None, ']') if line.contains(" [") => {}
            // Any other, and all that is quoted.
            _ => reader.put(at, c.encode_utf8(&mut [0; 4])),
        }
    }
}

/// Whether a shell takes `text`, with an `=` after it, for the name of a variable: `NAME=`, or `NAME+=`.
fn is_a_name(text: &str) -> bool {
    let text = text.strip_suffix('+').unwrap_or(text);
    !text.starts_with(|c: char| c.is_ascii_digit())
        && !text.is_empty()
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The first command in `text` as a shell splits it.
pub(crate) fn words(text: &str) -> Vec<String> {
    commands(text).0.into_iter().next().unwrap_or_default().words
}

/// Every command `markdown` shows: each on a line of a fenced block that runs `weft`, with the lines it goes on in, and
/// each in backticks in the text.
pub(crate) fn shown(markdown: &str) -> Vec<Shown> {
    let (mut shown, mut fence, mut paragraph) = (Vec::new(), None, Vec::new());
    let mut lines = (1..).zip(markdown.lines()).peekable();
    while let Some((line, whole)) = lines.next() {
        let text = whole.trim();
        let marker = ["```", "~~~"].into_iter().find(|marker| text.starts_with(marker));
        match fence {
            None => {
                if marker.is_none() {
                    paragraph.push((line, text));
                }
                if marker.is_some() || text.is_empty() {
                    in_sentences(&std::mem::take(&mut paragraph), &mut shown);
                }
                // A block in a list stands as far in as its fence.
                fence = marker.map(|marker| (marker, whole.len() - whole.trim_start().len()));
            }
            Some((open, _)) if marker == Some(open) => fence = None,
            Some((open, indent)) => {
                // Its end stays: `\ ` there is a space, and no line that goes on.
                let mut block = whole.trim_start().to_owned();
                let mut read = commands(&block);
                while read.1 {
                    // Not past the end of the block.
                    let next = lines.next_if(|(_, next)| !next.trim_start().starts_with(open));
                    let Some((_, next)) = next else { break };
                    let outside = next.len() - next.trim_start().len();
                    block.pop();
                    block.push_str(next.get(outside.min(indent)..).unwrap_or_default());
                    read = commands(&block);
                }
                keep(read.0, line, true, &mut shown);
            }
        }
    }
    in_sentences(&paragraph, &mut shown);
    shown
}

/// Those of `commands` that run `weft`.
fn keep(commands: Vec<Command>, line: usize, fenced: bool, shown: &mut Vec<Shown>) {
    let weft = commands.into_iter().filter(Command::runs_weft);
    shown.extend(weft.map(|Command { text, words }| Shown { line, text, fenced, words }));
}

/// The commands between backticks in one paragraph, whose lines may break inside one.
fn in_sentences(paragraph: &[(usize, &str)], shown: &mut Vec<Shown>) {
    let Some((first, _)) = paragraph.first() else { return };
    let text = paragraph.iter().map(|(_, text)| *text).collect::<Vec<_>>().join("\n");
    let mut line = *first;
    for (at, part) in text.split('`').enumerate() {
        if at % 2 == 1 {
            keep(commands(&part.replace('\n', " ")).0, line, false, shown);
        }
        line += part.matches('\n').count();
    }
}
