//! Words a server says of itself, held to what a person reads. An agent's report is kept and shown to everyone who
//! reads the server (the CLI, the dashboard, an agent over MCP), and a server is the customer's own: whoever has its
//! key writes what they like in one.

use std::fmt;
use std::ops::Deref;

use serde::{Deserialize, Deserializer, Serialize};

use crate::text::kept_chars;

/// One line of at most `MAX` characters, whatever was sent: the rest is cut, and what would break the line or turn
/// the words around it (a control character, an ANSI escape, a change of writing direction) is a space. Reading one
/// from JSON cuts it, so a report that holds these cannot hold more, nor can a row kept before it did.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct OneLine<const MAX: usize>(String);

/// A version a server says it runs.
pub type SaidVersion = OneLine<64>;

/// Why something is as it is, in a line a person can act on.
pub type SaidReason = OneLine<300>;

impl<const MAX: usize> OneLine<MAX> {
    #[must_use]
    pub fn new(words: &str) -> Self {
        let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        Self(words.chars().take(MAX).map(|c| if c.is_control() || turns(c) { ' ' } else { c }).collect())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<const MAX: usize> Deref for OneLine<MAX> {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl<const MAX: usize> fmt::Display for OneLine<MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<const MAX: usize> From<&str> for OneLine<MAX> {
    fn from(words: &str) -> Self {
        Self::new(words)
    }
}

impl<const MAX: usize> From<String> for OneLine<MAX> {
    fn from(words: String) -> Self {
        Self::new(&words)
    }
}

impl<const MAX: usize> From<OneLine<MAX>> for String {
    fn from(line: OneLine<MAX>) -> Self {
        line.0
    }
}

impl<'de, const MAX: usize> Deserialize<'de> for OneLine<MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Self::from)
    }
}

/// Text an agent sends whose lines are kept (why a build failed) or whose words nobody is shown (an id), of which
/// only the first `MAX` characters are read, a NUL being none ([`kept_chars`]):
/// `#[serde(deserialize_with = "weft_domain::cut_to::<200, _, _>")]`.
pub fn cut_to<'de, const MAX: usize, T, D>(deserializer: D) -> Result<T, D::Error>
where
    T: Cut + Deserialize<'de>,
    D: Deserializer<'de>,
{
    T::deserialize(deserializer).map(|said| said.cut(MAX))
}

/// What [`cut_to`] reads.
pub trait Cut {
    /// Its first `most` characters, without its NULs.
    #[must_use]
    fn cut(self, most: usize) -> Self;
}

impl Cut for String {
    fn cut(self, most: usize) -> Self {
        kept_chars(&self, most)
    }
}

impl<T: Cut> Cut for Option<T> {
    fn cut(self, most: usize) -> Self {
        self.map(|said| said.cut(most))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn keeps_what_a_server_honestly_says_as_it_said_it() {
        for said in
            ["0.1.9", "v1.20.0-rc.1+build.7", "refused: the CAA record of café.example forbids it", ""]
        {
            assert_eq!(SaidReason::new(said).as_str(), said);
        }
    }

    #[test]
    fn cuts_on_a_characters_edge_and_leaves_nothing_that_breaks_the_line() {
        assert_eq!(OneLine::<3>::new("ééééé").as_str(), "ééé");
        let forged = "0.1.9\u{1b}[2K\r\nsrv_2  online\u{202e}";
        assert_eq!(SaidVersion::new(forged).as_str(), "0.1.9 [2K  srv_2  online ");
    }

    #[test]
    fn cut_text_keeps_its_lines_and_what_is_short_enough() {
        assert_eq!(
            "exited with code 1:\n\u{e9}\u{e9}\u{e9}".to_owned().cut(21),
            "exited with code 1:\n\u{e9}"
        );
        assert_eq!(Some("no\nmore".to_owned()).cut(7), Some("no\nmore".to_owned()));
        assert_eq!(None::<String>.cut(7), None);
        assert_eq!("\0no\0\nmore".to_owned().cut(4), "no\nm", "a NUL, which Postgres refuses, takes no room");
    }

    proptest! {
        #[test]
        fn read_from_json_holds_one_line_of_at_most_its_length(said in ".{0,90}|[\\x00-\\x1f]{0,90}") {
            let read: SaidVersion = serde_json::from_value(serde_json::Value::String(said)).unwrap();
            prop_assert!(read.chars().count() <= 64 && !read.chars().any(char::is_control), "{read:?}");
            // Cut once, it reads back as it was kept.
            let again: SaidVersion = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
            prop_assert_eq!(again, read);
        }
    }
}
