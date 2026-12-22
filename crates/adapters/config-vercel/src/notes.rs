//! The lists a compatibility report is made of, each held to a size of its own whatever a file says: a name the file
//! chose is shown to a length, and a list holds so many notes and then says there are more. They count every note, so
//! the grade and the counts are the file's.

use serde::Serialize;
use weft_domain::shown_name;

/// The most notes one list holds, the last of them that there are more.
pub const MOST_NOTES: usize = 200;

/// One feature path in a compatibility report. Paths only — never env values, domains, or URLs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeatureNote {
    pub path: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weft: Option<String>,
}

/// One list as it is made: the notes it holds, and how many it was given.
#[derive(Debug, Default)]
pub(crate) struct Notes {
    held: Vec<FeatureNote>,
    pub(super) count: usize,
}

impl Notes {
    /// Notes the key at `path`, each part of it shown to a length: the names in it are the file's own.
    pub(super) fn add(&mut self, path: &[&str], message: &str, weft: Option<&str>) {
        self.count += 1;
        if self.held.len() + 1 < MOST_NOTES {
            self.held.push(note(path, message, weft));
        } else if self.held.len() < MOST_NOTES {
            let message = format!("only the first {} are listed; `counts` has them all", self.held.len());
            self.held.push(note(&["(more keys)"], &message, None));
        }
    }

    pub(super) fn listed(self) -> Vec<FeatureNote> {
        self.held
    }
}

pub(crate) fn note(path: &[&str], message: &str, weft: Option<&str>) -> FeatureNote {
    FeatureNote {
        path: path.iter().map(|part| shown_name(part)).collect(),
        message: message.to_owned(),
        weft: weft.map(str::to_owned),
    }
}
