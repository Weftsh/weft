//! What a deploy's configuration says that Weft does not apply, held to a size of its own. A key is named by the path
//! to it, and a file may give one long name to thousands of keys: said in full for each, 64 KB of `vercel.json` made
//! 149 MB of answer (21 December 2026). So a name is shown to a length, and a deploy says so many warnings and then
//! that there are more.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

/// The most warnings a deploy says, the last of them that there are more: what the control plane keeps of a build's.
pub const MOST_WARNINGS: usize = 50;
/// The most characters shown of a name a file chose, such as a key of `functions`.
pub const LONGEST_NAME: usize = 200;
/// The most characters of a warning's key, which holds such a name and where it stands, and of its message.
const LONGEST: usize = 500;

/// Something in the config that Weft did not apply. The deploy continues and its summary lists these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigWarning {
    /// The file it came from: `vercel.json`.
    pub file: String,
    /// The key or line: `regions`, `functions.api/*.js.memory`.
    pub key: String,
    pub message: String,
}

impl ConfigWarning {
    pub fn new(file: &str, key: &str, message: &str) -> Self {
        Self { file: file.to_owned(), key: cut(key, LONGEST).into(), message: cut(message, LONGEST).into() }
    }

    /// Adds this to `said`, or, past the most a deploy says, that there are more: once.
    pub(crate) fn add_to(self, said: &mut Vec<Self>) {
        if said.len() + 1 < MOST_WARNINGS {
            said.push(self);
        } else if said.len() < MOST_WARNINGS {
            let message = format!("not applied either: only the first {} are listed", said.len());
            said.push(Self { file: self.file, key: "(more keys)".to_owned(), message });
        }
    }
}

/// A name a file chose, as a path to one of its keys shows it: whole, or its first [`LONGEST_NAME`] characters.
pub fn shown_name(name: &str) -> Cow<'_, str> {
    cut(name, LONGEST_NAME)
}

fn cut(text: &str, longest: usize) -> Cow<'_, str> {
    match text.char_indices().nth(longest) {
        Some((at, _)) => Cow::Owned(format!("{}…", text.get(..at).unwrap_or_default())),
        None => Cow::Borrowed(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ConfigKind, DeploySpec};

    #[test]
    fn says_the_first_warnings_and_then_once_that_there_are_more() {
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        for i in 0..1_000 {
            spec.warn("vercel.json", &format!("key{i}"), "not supported by Weft; ignored");
        }
        assert_eq!(spec.warnings.len(), MOST_WARNINGS);
        assert_eq!(spec.warnings[48].key, "key48");
        let last = spec.warnings.last().unwrap();
        assert_eq!((last.file.as_str(), last.key.as_str()), ("vercel.json", "(more keys)"));
        assert_eq!(last.message, "not applied either: only the first 49 are listed");
    }

    #[test]
    fn shows_a_name_to_a_length_at_a_whole_character() {
        assert_eq!(shown_name("api/*.js"), "api/*.js");
        assert_eq!(shown_name(&"é".repeat(LONGEST_NAME)), "é".repeat(LONGEST_NAME));
        assert_eq!(shown_name(&"é".repeat(LONGEST_NAME + 1)), format!("{}…", "é".repeat(LONGEST_NAME)));
        let long = ConfigWarning::new("vercel.json", &"k".repeat(32_000), &"m".repeat(32_000));
        assert!(long.key.len() + long.message.len() < 1_100);
    }
}
