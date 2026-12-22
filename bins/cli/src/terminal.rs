//! What a terminal is given: the words, and none of the commands in them. A name in a repository's `vercel.json`, a
//! commit's message, a teammate's project or a line an app logged is somebody else's text, and a terminal takes a
//! control character in it as an order: retitle the window, wipe the line above, put text in the clipboard. Such a
//! character is shown as it is written (`\x1b`), and does nothing. A line's end, a tab and the colours an app logs in
//! are let through. Only a terminal is written to so: a file and another program are given every byte.

use std::io::{self, IsTerminal, Write};

/// The most characters between `ESC [` and `m` of a colour let through: `38;2;255;255;255;48;2;255;255;255` is 35.
const LONGEST_COLOUR: usize = 40;

/// The program's own output, for `main` alone.
pub fn output() -> Box<dyn Write> {
    to(io::stdout().lock())
}

/// Where the program says what went wrong, for `main` alone.
pub fn errors() -> Box<dyn Write> {
    to(io::stderr().lock())
}

fn to(stream: impl Write + IsTerminal + 'static) -> Box<dyn Write> {
    if stream.is_terminal() { Box::new(Terminal::new(stream)) } else { Box::new(stream) }
}

/// A terminal, given text that others wrote. What is still held when the program ends is the start of an order whose
/// rest never came, and is left out.
struct Terminal<W> {
    to: W,
    /// What may yet be a colour, a two-byte control character or a line's end, kept until the rest of it comes.
    held: Vec<u8>,
}

impl<W: Write> Terminal<W> {
    fn new(to: W) -> Self {
        Self { to, held: Vec::new() }
    }

    /// Takes one byte: written, shown, or held until what follows says which.
    fn take(&mut self, byte: u8, line: &mut Vec<u8>) {
        match (self.held.as_slice(), byte) {
            ([], 0x1b | 0xc2 | b'\r') => self.held.push(byte),
            ([], _) => shown(byte, line),
            // A C1 control character in UTF-8: `CSI` is one, which some terminals take for `ESC [`.
            ([0xc2], 0x80..=0x9f) => {
                self.held.clear();
                line.extend_from_slice(format!("\\x{byte:02x}").as_bytes());
            }
            ([0xc2], _) | ([b'\r'], b'\n') => {
                line.append(&mut self.held);
                line.push(byte);
            }
            ([0x1b], b'[') => self.held.push(byte),
            ([0x1b, b'[', ..], b'0'..=b'9' | b';' | b':') if self.held.len() < LONGEST_COLOUR => {
                self.held.push(byte)
            }
            ([0x1b, b'[', ..], b'm') => {
                line.append(&mut self.held);
                line.push(byte);
            }
            _ => {
                self.let_go(line);
                self.take(byte, line);
            }
        }
    }

    /// What was held turned out to be nothing a terminal is given: shown.
    fn let_go(&mut self, line: &mut Vec<u8>) {
        for byte in std::mem::take(&mut self.held) {
            shown(byte, line);
        }
    }
}

/// Adds a byte to `line`, a control character as it is written.
fn shown(byte: u8, line: &mut Vec<u8>) {
    if byte.is_ascii_control() && !matches!(byte, b'\n' | b'\t') {
        line.extend_from_slice(format!("\\x{byte:02x}").as_bytes());
    } else {
        line.push(byte);
    }
}

impl<W: Write> Write for Terminal<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut line = Vec::with_capacity(bytes.len());
        for byte in bytes {
            self.take(*byte, &mut line);
        }
        self.to.write_all(&line).map(|()| bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(parts: &[&[u8]]) -> String {
        let mut to = Vec::new();
        let mut terminal = Terminal::new(&mut to);
        for part in parts {
            terminal.write_all(part).unwrap();
        }
        drop(terminal);
        String::from_utf8(to).unwrap()
    }

    #[test]
    fn shows_an_order_to_the_terminal_and_does_not_give_it() {
        // Its title, a line gone over, a screen wiped, the clipboard, and the same begun by `CSI` in one character.
        assert_eq!(given(&[b"\x1b]0;yours\x07"]), "\\x1b]0;yours\\x07");
        assert_eq!(given(&[b"no\rok"]), "no\\x0dok");
        assert_eq!(given(&[b"\x1b[2J\x1b[1A"]), "\\x1b[2J\\x1b[1A");
        assert_eq!(given(&[b"\x1b]52;c;cm0=\x1b\\"]), "\\x1b]52;c;cm0=\\x1b\\");
        assert_eq!(given(&["\u{9b}2J".as_bytes()]), "\\x9b2J");
        assert_eq!(given(&[b"\x08\x7f"]), "\\x08\\x7f");
    }

    #[test]
    fn gives_the_words_their_lines_and_their_colours_as_they_are() {
        for text in
            ["né 日本 \u{a0}©\n", "a\tb\r\n", "\x1b[31mred\x1b[0m\n", "\x1b[1;38;2;255;0;12mx\x1b[m\n"]
        {
            assert_eq!(given(&[text.as_bytes()]), text);
        }
    }

    #[test]
    fn a_colour_that_goes_on_for_ever_is_not_kept_for_ever() {
        let long = [b"\x1b[".as_slice(), &b"1;".repeat(1_000), b"m\n"].concat();
        assert_eq!(given(&[&long]), format!("\\x1b[{}m\n", "1;".repeat(1_000)));
    }

    #[test]
    fn gives_the_same_wherever_the_text_is_cut() {
        let text = "a\x1b[31mb\x1b[2Jc\u{9b}d\u{a0}e\r\nf\rg\x1b\x1b[0m\x1b]0;h\x07\n".as_bytes();
        let whole = given(&[text]);
        assert_eq!(whole, "a\x1b[31mb\\x1b[2Jc\\x9bd\u{a0}e\r\nf\\x0dg\\x1b\x1b[0m\\x1b]0;h\\x07\n");
        for at in 0..=text.len() {
            let (first, rest) = text.split_at(at);
            assert_eq!(given(&[first, rest]), whole, "cut at {at}");
        }
    }
}
