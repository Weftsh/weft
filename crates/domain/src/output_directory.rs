//! The folder of a project its files are served from, once its build is done (`outputDirectory`), read once.
//!
//! It is written by people, so one folder has many spellings: `dist`, `./dist`, `dist/` and `/dist` are all the
//! project's `dist`, as on Vercel, which joins the setting to the project's folder. What the router serves is decided
//! on what was read here, never on the text (`DeploySpec::serves`).

use std::fmt;

use serde::{Deserialize, Serialize};

/// An output directory. Reading one back never fails, so a deploy whose configuration was kept before it was checked is
/// still read; one that is no folder of the project's stays what it is, and nothing is served from it (`Place::Outside`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct OutputDirectory(Read);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Read {
    Project,
    Inside(String),
    Outside(String),
}

/// Where an output directory is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place<'a> {
    /// The project's own folder (`.`), which holds its source too.
    Project,
    /// The folder inside it with this path: names alone, joined by `/`.
    Inside(&'a str),
    /// No folder of the project's.
    Outside,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("must be a folder inside the project's, such as `dist`, which `{0}` is not")]
pub struct OutputDirectoryError(String);

impl OutputDirectory {
    /// The folder `text` names, from the project's own; an error for one outside it (`../dist`), one in `.git`, or one
    /// written with a backslash or a control character. `.` and the empty text are the project's own folder.
    pub fn parse(text: &str) -> Result<Self, OutputDirectoryError> {
        let read = Self::from(text);
        match read.0 {
            Read::Outside(text) => Err(OutputDirectoryError(text)),
            Read::Project | Read::Inside(_) => Ok(read),
        }
    }

    pub fn place(&self) -> Place<'_> {
        match &self.0 {
            Read::Project => Place::Project,
            Read::Inside(folder) => Place::Inside(folder),
            Read::Outside(_) => Place::Outside,
        }
    }

    /// Its name, to show a person: `.` for the project's own folder.
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Read::Project => ".",
            Read::Inside(text) | Read::Outside(text) => text,
        }
    }
}

impl From<&str> for OutputDirectory {
    fn from(text: &str) -> Self {
        let mut folders = Vec::new();
        for name in text.split('/').filter(|name| !name.is_empty() && *name != ".") {
            let inside = if name == ".." {
                folders.pop().is_some()
            } else {
                folders.push(name);
                name != ".git" && !name.contains(|c: char| c == '\\' || c.is_control())
            };
            if !inside {
                return Self(Read::Outside(text.to_owned()));
            }
        }
        Self(if folders.is_empty() { Read::Project } else { Read::Inside(folders.join("/")) })
    }
}

impl From<String> for OutputDirectory {
    fn from(text: String) -> Self {
        Self::from(text.as_str())
    }
}

impl From<OutputDirectory> for String {
    fn from(directory: OutputDirectory) -> Self {
        directory.as_str().to_owned()
    }
}

impl fmt::Display for OutputDirectory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn reads_each_way_a_folder_is_written_as_the_folder_it_is() {
        for (text, folder) in [
            ("dist", "dist"),
            ("./dist", "dist"),
            ("dist/", "dist"),
            ("/dist", "dist"),
            ("dist//client/.", "dist/client"),
            ("src/../dist", "dist"),
            (".vercel/output/static", ".vercel/output/static"),
        ] {
            assert_eq!(OutputDirectory::parse(text).unwrap().place(), Place::Inside(folder), "{text}");
        }
        for text in [".", "./", "", "/", "dist/.."] {
            let read = OutputDirectory::parse(text).unwrap();
            assert_eq!((read.place(), read.as_str()), (Place::Project, "."), "`{text}`");
        }
    }

    #[test]
    fn refuses_a_folder_that_is_none_of_the_projects() {
        for text in ["..", "../dist", "dist/../../dist", "/../etc", ".git", "dist/.git/x", "di\\st", "di\nst"]
        {
            let refused = OutputDirectory::parse(text).unwrap_err().to_string();
            assert!(refused.contains(&format!("`{text}`")) && refused.contains("inside"), "{refused}");
            assert_eq!(OutputDirectory::from(text).place(), Place::Outside, "{text}");
        }
    }

    #[test]
    fn reads_back_one_kept_before_it_was_checked_and_keeps_its_name() {
        let read: OutputDirectory = serde_json::from_str("\"../dist\"").unwrap();
        assert_eq!((read.place(), read.as_str()), (Place::Outside, "../dist"));
        assert_eq!(serde_json::to_string(&read).unwrap(), "\"../dist\"");
        let read: OutputDirectory = serde_json::from_str("\"./dist/\"").unwrap();
        assert_eq!(serde_json::to_string(&read).unwrap(), "\"dist\"");
    }

    proptest! {
        #[test]
        fn a_folder_it_accepts_is_made_of_plain_names_alone(text in "[a.g/\\\\it]{0,14}") {
            let read = OutputDirectory::from(text.as_str());
            if let Place::Inside(folder) = read.place() {
                let mut names = folder.split('/');
                prop_assert!(names.all(|name| !["", ".", "..", ".git"].contains(&name)), "{} from {}", folder, text);
            }
            prop_assert_eq!(OutputDirectory::from(read.as_str()), read);
        }
    }
}
