//! Text from outside Weft (what an agent says, what a program printed, what a vendor answered), held to what Weft keeps:
//! no NUL, which Postgres refuses to store, so one in a line would stop every line sent with it, and no more than its
//! place holds, so nobody fills the store. Every other control character stays: it is what was said, and each surface
//! that shows it makes it harmless there (the CLI's screen, the browser's text nodes).

use std::fmt;
use std::ops::Deref;

use serde::{Deserialize, Deserializer, Serialize};

/// `text` as Weft keeps it: without its NULs, and cut at the last whole character within `most` bytes.
pub fn kept(text: &str, most: usize) -> String {
    let mut kept = String::with_capacity(text.len().min(most));
    for c in text.chars().filter(|c| *c != '\0') {
        if kept.len() + c.len_utf8() > most {
            break;
        }
        kept.push(c);
    }
    kept
}

/// As [`kept`], for a place whose room is said in characters.
pub fn kept_chars(text: &str, most: usize) -> String {
    text.chars().filter(|c| *c != '\0').take(most).collect()
}

/// `text` without its NULs and as long as it is: for a store, whose caller has cut it already.
pub fn without_nul(text: impl Into<String>) -> String {
    let mut text = text.into();
    if text.contains('\0') {
        text.retain(|c| c != '\0');
    }
    text
}

/// Text held to `MOST` bytes with no NUL (see the module), however it was made: there is no way to one that is longer,
/// and reading one from the wire cuts it rather than refuse all that came with it.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Text<const MOST: usize>(String);

impl<const MOST: usize> Text<MOST> {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<const MOST: usize> From<&str> for Text<MOST> {
    fn from(text: &str) -> Self {
        Self(kept(text, MOST))
    }
}

impl<const MOST: usize> From<String> for Text<MOST> {
    fn from(text: String) -> Self {
        let fits = text.len() <= MOST && !text.contains('\0');
        Self(if fits { text } else { kept(&text, MOST) })
    }
}

impl<const MOST: usize> From<&String> for Text<MOST> {
    fn from(text: &String) -> Self {
        Self::from(text.as_str())
    }
}

impl<const MOST: usize> From<Text<MOST>> for String {
    fn from(text: Text<MOST>) -> Self {
        text.0
    }
}

impl<const MOST: usize> Deref for Text<MOST> {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl<const MOST: usize> fmt::Debug for Text<MOST> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl<const MOST: usize> fmt::Display for Text<MOST> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<const MOST: usize> PartialEq<str> for Text<MOST> {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl<const MOST: usize> PartialEq<&str> for Text<MOST> {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl<'de, const MOST: usize> Deserialize<'de> for Text<MOST> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        String::deserialize(from).map(Self::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_the_nuls_and_cuts_at_a_whole_character() {
        assert_eq!(kept("a\0b\0", 10), "ab");
        assert_eq!(kept("aéé", 4), "aé", "a character is never cut in two");
        assert_eq!(kept("\0\0\0abc", 3), "abc", "a NUL takes no room");
        assert_eq!(kept_chars("é\0éé", 2), "éé");
        assert_eq!(without_nul("no\0where"), "nowhere");
    }

    #[test]
    fn leaves_what_fits_as_it_was_said_colours_and_all() {
        let line = "\u{1b}[31mfailed\u{1b}[0m\tat 3:14 \u{1f600}";
        assert_eq!(kept(line, 100), line);
        assert_eq!(Text::<100>::from(line), *line);
        assert_eq!(Text::<100>::from(line.to_owned()).as_str(), line);
    }

    #[test]
    fn a_text_is_held_however_it_was_made() {
        let long = format!("{}\0", "x".repeat(50));
        let made = [
            Text::<8>::from(long.as_str()),
            Text::<8>::from(long.clone()),
            serde_json::from_value(serde_json::json!(long)).unwrap(),
        ];
        for text in made {
            assert_eq!(text.as_str(), "xxxxxxxx");
        }
        assert_eq!(
            serde_json::to_string(&Text::<8>::from("a\"b")).unwrap(),
            r#""a\"b""#,
            "a string on the wire"
        );
    }
}
