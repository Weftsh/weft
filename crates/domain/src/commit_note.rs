//! What a commit says of itself (decision 0141): its message and its author's name, which Vercel gives a deploy's
//! build, Ignored Build Step and running app (`VERCEL_GIT_COMMIT_MESSAGE`, `VERCEL_GIT_COMMIT_AUTHOR_NAME`). Both are
//! whatever whoever made the commit wrote, so each is held to what an environment variable can carry: no NUL, and
//! no more than the 2048 bytes Vercel cuts a message at.

use serde::{Deserialize, Serialize};

/// The most of a message, in bytes, a deploy is given, as Vercel gives it; an author's name is held to it too.
pub const COMMIT_NOTE_BYTES: usize = 2048;

/// A commit's message and its author's name, held (see the module).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Written")]
pub struct CommitNote {
    message: String,
    author: String,
}

/// A note as it was written down, held again as it is read back.
#[derive(Deserialize)]
struct Written {
    message: String,
    author: String,
}

impl From<Written> for CommitNote {
    fn from(written: Written) -> Self {
        Self::new(&written.message, &written.author)
    }
}

impl CommitNote {
    /// `message` with no space at its end, as GitHub gives it, and `author`, each held.
    pub fn new(message: &str, author: &str) -> Self {
        Self { message: held_message(message), author: held(author.trim()) }
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn author(&self) -> &str {
        &self.author
    }

    /// The subject line: the first line of the message.
    pub fn title(&self) -> &str {
        commit_title(&self.message)
    }

    /// The description after the subject, when there is one (everything after the first line, with a leading blank
    /// line dropped).
    pub fn body(&self) -> Option<&str> {
        commit_body(&self.message)
    }
}

/// A commit message held as [`CommitNote`] holds one: trailing space gone, NULs dropped, cut within
/// [`COMMIT_NOTE_BYTES`].
pub fn held_message(message: &str) -> String {
    held(message.trim_end())
}

/// The subject line of a held commit message: its first line.
pub fn commit_title(message: &str) -> &str {
    message.split('\n').next().unwrap_or(message)
}

/// The body of a held commit message: everything after the first line, with a leading blank line dropped; none when
/// empty.
pub fn commit_body(message: &str) -> Option<&str> {
    let rest = message.split_once('\n')?.1;
    let body = rest.strip_prefix('\n').unwrap_or(rest).trim_end();
    (!body.is_empty()).then_some(body)
}

/// `text` without its NULs, cut at the last whole character within [`COMMIT_NOTE_BYTES`].
fn held(text: &str) -> String {
    let mut kept = String::new();
    for c in text.chars().filter(|c| *c != '\0') {
        if kept.len() + c.len_utf8() > COMMIT_NOTE_BYTES {
            break;
        }
        kept.push(c);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_whole_message_and_its_author_with_no_space_at_the_end() {
        let note = CommitNote::new("Fix the cart\n\nIt dropped the last item.\n", " Ada Lovelace\n");
        assert_eq!(note.message(), "Fix the cart\n\nIt dropped the last item.");
        assert_eq!(note.author(), "Ada Lovelace");
    }

    #[test]
    fn cuts_a_message_past_2048_bytes_at_a_whole_character() {
        let long = format!("{}é tail", "a".repeat(2047));
        let note = CommitNote::new(&long, "Ada");
        assert_eq!(note.message(), "a".repeat(2047));
        let exact = "b".repeat(2048);
        assert_eq!(CommitNote::new(&exact, "Ada").message(), exact);
        assert_eq!(CommitNote::new("x", &"c".repeat(5000)).author().len(), COMMIT_NOTE_BYTES);
    }

    #[test]
    fn drops_the_nuls_no_environment_variable_can_carry() {
        let note = CommitNote::new("one\0two", "A\0da");
        assert_eq!((note.message(), note.author()), ("onetwo", "Ada"));
    }

    #[test]
    fn a_note_read_back_is_held_as_one_made_here() {
        let read: CommitNote = serde_json::from_str(r#"{"message":"a\u0000b  ","author":"Ada"}"#).unwrap();
        assert_eq!(read, CommitNote::new("ab", "Ada"));
        let written = serde_json::to_string(&CommitNote::new("Fix", "Ada")).unwrap();
        assert_eq!(written, r#"{"message":"Fix","author":"Ada"}"#);
    }

    #[test]
    fn splits_a_message_into_its_title_and_body() {
        let note = CommitNote::new("Fix the cart\n\nIt dropped the last item.\n", "Ada");
        assert_eq!(note.title(), "Fix the cart");
        assert_eq!(note.body(), Some("It dropped the last item."));
        let title_only = CommitNote::new("Fix the cart\n", "Ada");
        assert_eq!((title_only.title(), title_only.body()), ("Fix the cart", None));
        assert_eq!(commit_title("one line"), "one line");
        assert_eq!(commit_body("one line"), None);
        assert_eq!(commit_body("title\nbody without a blank line"), Some("body without a blank line"));
    }
}
