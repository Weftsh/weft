//! Lines of Weft's own that a server hands to the control plane, from its agent or its router, for as long as it is
//! switched on (decision 0939). Never what an app or a build printed: that is `POST /v1/agent/logs`.

use serde::{Deserialize, Serialize};
use weft_domain::log_line::{FieldValue, Program};
use weft_domain::{OneLine, SaidVersion};

use crate::LinesFrom;
use crate::bounded::{First, LONGEST_LINE, Name, Text};

/// Agent route that takes a batch of lines.
pub const WEFT_LINES_ROUTE: (crate::operations::Method, &str) =
    (crate::operations::Method::Post, "/v1/agent/weft-lines");

/// The most lines read of one batch.
pub const MOST_LINES: usize = 100;
/// The most fields read of one line: more than there are names that may leave.
pub const MOST_FIELDS: usize = 32;
/// The most bytes of a batch.
pub const LARGEST_BATCH: usize = 512 * 1024;

/// Body of `POST /v1/agent/weft-lines`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeftLines {
    pub server: Name,
    pub program: LinesOf,
    /// The release of the program that wrote the lines.
    pub release: SaidVersion,
    pub lines: First<WeftLine, MOST_LINES>,
}

/// The program that wrote a batch. A word that is neither refuses the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinesOf {
    Agent,
    Router,
}

impl From<LinesOf> for Program {
    fn from(of: LinesOf) -> Self {
        match of {
            LinesOf::Agent => Self::Agent,
            LinesOf::Router => Self::Router,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeftLine {
    /// When it was written, in milliseconds since the epoch.
    pub at: u64,
    /// A word, not one of a list: a line of a level this release does not know is left out, not its whole batch.
    pub level: Name,
    /// Longer than a module may be, so one cut here is still too long to be one.
    pub module: OneLine<300>,
    pub message: Text<LONGEST_LINE>,
    #[serde(default, skip_serializing_if = "First::is_empty")]
    pub fields: First<WeftField, MOST_FIELDS>,
}

/// A field of a line, in a list and not a map so that its name is held to a size too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeftField {
    pub name: Name,
    pub value: WeftValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WeftValue {
    Flag(bool),
    Whole(i64),
    Fraction(f64),
    Text(Text<LONGEST_LINE>),
}

impl From<WeftValue> for FieldValue {
    fn from(said: WeftValue) -> Self {
        match said {
            WeftValue::Flag(flag) => Self::Flag(flag),
            WeftValue::Whole(number) => Self::Whole(number),
            WeftValue::Fraction(number) => Self::Fraction(number),
            WeftValue::Text(text) => Self::Text(whole_words(text)),
        }
    }
}

/// `said`, less what its cut may have left half of. Half a key or an address no longer reads as one, and a quote that
/// lost its end hides only its first line, so of text that was cut across lines the first alone is kept.
pub fn whole_words(said: Text<LONGEST_LINE>) -> String {
    let mut said = String::from(said);
    // The character that did not fit is 4 bytes at most, so no cut text is shorter than this.
    if said.len() + 3 >= LONGEST_LINE {
        said.truncate(said.find('\n').or_else(|| said.rfind(char::is_whitespace)).unwrap_or(0));
    }
    said
}

/// What a batch is answered.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinesTaken {
    /// From which level to send lines from here on. Without it the agent is to stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines_from: Option<LinesFrom>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_field_is_text_a_number_or_yes_or_no_and_nothing_else() {
        let read = |value| serde_json::from_value::<WeftValue>(value).ok().map(FieldValue::from);
        assert_eq!(read(json!("3")), Some(FieldValue::Text("3".to_owned())));
        assert_eq!(read(json!(-3)), Some(FieldValue::Whole(-3)));
        assert_eq!(read(json!(0.5)), Some(FieldValue::Fraction(0.5)));
        assert_eq!(read(json!(true)), Some(FieldValue::Flag(true)));
        assert_eq!([json!(null), json!(["a"]), json!({"a": 1})].map(read), [None, None, None]);
    }

    #[test]
    fn text_that_was_cut_ends_before_what_the_cut_left_half_of() {
        let read = |said: String| whole_words(Text::from(said));
        let fits = format!("{} end", "é".repeat(1_000));
        assert_eq!(read(fits.clone()), fits, "as much as leaves of any line is never cut here");
        assert_eq!(read(format!("one two {}", "é".repeat(LONGEST_LINE))), "one two");
        assert_eq!(read(format!("said \"one\ntwo {}\"", "x".repeat(LONGEST_LINE))), "said \"one");
        assert_eq!(read("x".repeat(LONGEST_LINE + 1)), "");
    }
}
