//! A preview's smoke test (decision 0084): how `GET /` answered on its own server once that server routed it, and the
//! address its screenshot is served at, on the preview's own host. A server says it; a deployment keeps it.

use serde::{Deserialize, Serialize};

/// Where a preview's screenshots are served, on its own host: `/_weft/screenshots/<token>.png`.
pub const SCREENSHOT_PATH: &str = "/_weft/screenshots/";

/// The most of a note a deployment keeps, in characters.
pub const LONGEST_SMOKE_NOTE: usize = 300;

/// How a preview answered its smoke test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmokeTest {
    /// The status `GET /` answered with; none when nothing answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// How long it took to answer, or to give up, in milliseconds.
    pub millis: u64,
    /// Why nothing answered, or why there is no screenshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Its screenshot, when its server took one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshot: Option<ScreenshotToken>,
}

impl SmokeTest {
    /// What a person reads of it: `GET / answered 200 in 312 ms`, and why there is no screenshot when its server
    /// says (`; no screenshot: ...`), or why nothing answered.
    pub fn said(&self) -> String {
        let took = duration(self.millis);
        match (self.status, self.note.as_deref()) {
            (Some(status), None) => format!("GET / answered {status} in {took}"),
            (Some(status), Some(note)) => format!("GET / answered {status} in {took}; {note}"),
            (None, None) => format!("GET / got no answer in {took}"),
            (None, Some(note)) => format!("GET / got no answer in {took}: {note}"),
        }
    }

    /// As a deployment keeps it: its note on one line, of `LONGEST_SMOKE_NOTE` characters at most.
    #[must_use]
    pub fn bounded(self) -> Self {
        let note = self.note.map(|note| {
            let line = note.split_whitespace().collect::<Vec<_>>().join(" ");
            line.chars().take(LONGEST_SMOKE_NOTE).collect::<String>()
        });
        Self { note: note.filter(|note| !note.is_empty()), ..self }
    }
}

/// A duration in the words a person reads it in: `312 ms`, `4.1 s`.
fn duration(millis: u64) -> String {
    if millis < 1_000 {
        format!("{millis} ms")
    } else {
        format!("{}.{} s", millis / 1_000, (millis % 1_000) / 100)
    }
}

/// The name of a screenshot: 32 lowercase hexadecimal digits, 128 random bits, which is all its address holds, so
/// it can be written into a pull request's comment as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ScreenshotToken(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a screenshot's name is 32 lowercase hexadecimal digits, not `{0}`")]
pub struct InvalidScreenshotToken(pub String);

impl ScreenshotToken {
    pub fn parse(text: &str) -> Result<Self, InvalidScreenshotToken> {
        let hex = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
        if text.len() == 32 && text.chars().all(hex) {
            Ok(Self(text.to_owned()))
        } else {
            Err(InvalidScreenshotToken(text.chars().take(40).collect()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The path it is served at on the preview's host: `/_weft/screenshots/<token>.png`.
    pub fn path(&self) -> String {
        format!("{SCREENSHOT_PATH}{}.png", self.0)
    }

    /// The token a request's path names, if it is a screenshot's address.
    pub fn of_path(path: &str) -> Option<Self> {
        let name = path.strip_prefix(SCREENSHOT_PATH)?.strip_suffix(".png")?;
        Self::parse(name).ok()
    }
}

impl TryFrom<String> for ScreenshotToken {
    type Error = InvalidScreenshotToken;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<ScreenshotToken> for String {
    fn from(token: ScreenshotToken) -> Self {
        token.0
    }
}

#[cfg(test)]
#[path = "smoke_tests.rs"]
mod tests;
