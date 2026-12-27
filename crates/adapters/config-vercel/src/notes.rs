//! The lists a compatibility report is made of, each held to a size of its own whatever a file says: a name the file
//! chose is shown to a length, and a list holds so many notes and then says there are more. They count every note, so
//! the grade and the counts are the file's.

use serde::Serialize;
use weft_domain::shown_name;

/// The most notes one list holds, the last of them that there are more.
pub const MOST_NOTES: usize = 200;

/// The longest name of a setting that is counted. Vercel's own are shorter.
const LONGEST_COUNTED: usize = 40;

/// One feature path in a compatibility report. Paths only — never env values, domains, or URLs. The names in a path are
/// the file's own, a file's or a domain among them: it is for whoever sent the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeatureNote {
    pub path: String,
    /// What may be counted of the path: the setting's name, without the visitor's own names. No part of the answer.
    #[serde(skip)]
    pub counted: Option<String>,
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
        counted: counted(path),
        message: message.to_owned(),
        weft: weft.map(str::to_owned),
    }
}

/// The setting at `path`, as weft.sh/privacy says it is counted: by its name, with no file and no domain. A pattern in
/// `functions` names files, so it is a `*`. A path of any other shape is not counted.
fn counted(path: &[&str]) -> Option<String> {
    let (within, name) = match *path {
        [name] => ("", name),
        ["functions.", _] => return Some("functions.*".to_owned()),
        ["functions.", _, ".", name] => ("functions.*.", name),
        ["images.", _, name] => ("images.remotePatterns.", name),
        [within @ ("images." | "git." | "build."), name] => (within, name),
        _ => return None,
    };
    is_setting(name).then(|| format!("{within}{name}"))
}

/// Whether `name` is spelled as Vercel spells its settings: letters alone, the first of them small. A file, a domain, a
/// branch, a variable and a key are not.
fn is_setting(name: &str) -> bool {
    name.len() <= LONGEST_COUNTED
        && name.starts_with(|first: char| first.is_ascii_lowercase())
        && name.chars().all(|letter| letter.is_ascii_alphabetic())
}
