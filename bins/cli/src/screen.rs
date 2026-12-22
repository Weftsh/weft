//! What everything the CLI prints passes through on its way to a terminal. Apps' logs, builds, commands and servers put
//! text of anyone's choosing in it, and a terminal obeys what is in the text: it would move to earlier lines and write
//! over them, change its title, or put a command on the clipboard. Colours stay, up to the end of their line; the rest
//! of what controls a terminal goes, and what was written around it is left to be seen.

use std::io::{Result, Write};

use crate::{Cli, Command, EnvCommand};

/// Who reads what a command prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reader {
    /// A person, at a terminal.
    Person,
    /// A program, through `--json` or `weft mcp`: what would control a terminal is written as JSON escapes it, which
    /// says the same. Only what JSON leaves as it is comes this far: DEL, and the C1 controls.
    Json,
    /// A file, which must hold a value as it was set: `weft env pull`, of the team's own variables.
    File,
}

impl Reader {
    pub(crate) const fn of(cli: &Cli) -> Self {
        match cli.command {
            _ if cli.json => Self::Json,
            Command::Mcp => Self::Json,
            Command::Env(EnvCommand::Pull { .. }) => Self::File,
            _ => Self::Person,
        }
    }
}

const ESC: u8 = 0x1b;
/// The first byte of a C1 control in UTF-8 (`ESC [` has one, U+009B), and of the letters after them.
const C1: u8 = 0xc2;
/// A colour is never longer; what goes on is no sequence.
const LONGEST: usize = 32;

/// Writes to `to` what is safe for `reader` to read.
pub(crate) struct Screen<'a> {
    to: &'a mut dyn Write,
    pub(crate) reader: Reader,
    /// The start of what may be a control, until the byte that decides it.
    held: Vec<u8>,
    /// Whether this line has set a colour and not put it back.
    coloured: bool,
}

impl<'a> Screen<'a> {
    pub(crate) fn new(to: &'a mut dyn Write) -> Self {
        Self { to, reader: Reader::Person, held: Vec::new(), coloured: false }
    }

    fn byte(&mut self, b: u8, safe: &mut Vec<u8>) {
        match self.held.as_slice() {
            [] => self.plain(b, safe),
            [ESC] if b == b'[' => self.held.push(b),
            [ESC, _, ..] if (b' '..=b'?').contains(&b) && self.held.len() < LONGEST => self.held.push(b),
            [ESC, _, params @ ..] => {
                let ends = (b'@'..=b'~').contains(&b);
                if ends && b == b'm' && params.iter().all(|p| p.is_ascii_digit() || b";:".contains(p)) {
                    self.coloured = !matches!(params, [] | [b'0']);
                    safe.extend_from_slice(&self.held);
                    safe.push(b);
                } else if !ends {
                    // No sequence after all: what was written goes on without its ESC.
                    safe.extend(self.held.iter().skip(1));
                }
                self.held.clear();
                if !ends {
                    self.plain(b, safe);
                }
            }
            [C1] => {
                self.held.clear();
                match (b, self.reader) {
                    (0x80..=0x9f, Reader::Json) => safe.extend_from_slice(format!("\\u{b:04x}").as_bytes()),
                    (0x80..=0x9f, _) => {}
                    _ => safe.extend_from_slice(&[C1, b]),
                }
            }
            held => {
                // A carriage return goes back over the line, as a progress bar does: what follows goes beside it.
                if held == b"\r" && b != b'\n' {
                    safe.push(b' ');
                }
                self.held.clear();
                self.plain(b, safe);
            }
        }
    }

    fn plain(&mut self, b: u8, safe: &mut Vec<u8>) {
        match b {
            ESC | C1 | b'\r' => self.held.push(b),
            b'\n' if self.coloured => {
                self.coloured = false;
                safe.extend_from_slice(b"\x1b[0m\n");
            }
            0x7f if self.reader == Reader::Json => safe.extend_from_slice(b"\\u007f"),
            b'\n' | b'\t' | b' '..=b'~' | 0x80.. => safe.push(b),
            _ => {}
        }
    }
}

impl Write for Screen<'_> {
    fn write(&mut self, text: &[u8]) -> Result<usize> {
        if self.reader == Reader::File {
            return self.to.write(text);
        }
        let mut safe = Vec::with_capacity(text.len() + 8);
        for b in text {
            self.byte(*b, &mut safe);
        }
        self.to.write_all(&safe)?;
        Ok(text.len())
    }

    fn flush(&mut self) -> Result<()> {
        self.to.flush()
    }
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
