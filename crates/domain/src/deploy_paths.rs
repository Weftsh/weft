//! A project's deploy paths: the files and folders of its repository that a push has to change to deploy it, so that
//! several projects share one repository (epic 2504, decision 2505).

use std::fmt;

use crate::glob::path_matches;

/// The most paths a project has, so that no list is slow to check.
pub const MOST_DEPLOY_PATHS: usize = 20;

/// The longest a path is, in bytes, with the `!` in front of it.
const LONGEST: usize = 255;

/// How many paths the reason for a skipped push names.
const NAMED: usize = 3;

/// Why a text is no list of deploy paths. Each names the path, as [`named`] writes it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeployPathsError {
    #[error(
        "the deploy path `{0}` starts with `/`: write it from the top of the repository, such as web/site"
    )]
    Absolute(String),
    #[error(
        "the deploy path `{0}` has `.`, `..`, `.git` or nothing between two slashes: name a file or folder"
    )]
    Folder(String),
    #[error("the deploy path `{0}` has a `\\` or a control character: folders are separated by `/`")]
    Character(String),
    #[error("the deploy path `{0}` leaves nothing out: write a path after it, such as !docs")]
    Nothing(String),
    #[error(
        "the deploy path `{0}` has `?`, `{{` or `}}`: only `*` and `**` are patterns, so write one path for each"
    )]
    Pattern(String),
    #[error("the deploy path `{0}` is over {LONGEST} bytes")]
    TooLong(String),
    #[error("the deploy path `{0}` is one too many: a project has at most {MOST_DEPLOY_PATHS}")]
    TooMany(String),
}

/// The paths a project deploys on, in the order they were given, which does not matter to what they match. Each is a
/// file, a folder or a pattern with `*` and `**`, from the top of the repository; one with `!` in front leaves files
/// out. None: every push deploys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeployPaths(Vec<String>);

impl DeployPaths {
    /// The paths of `text`, which has commas between them. Empty parts are passed over, and a path given twice is one.
    pub fn parse(text: &str) -> Result<Self, DeployPathsError> {
        let mut paths = Vec::new();
        for part in text.split(',').map(str::trim).filter(|part| !part.is_empty()) {
            let path = read(part)?;
            if paths.contains(&path) {
                continue;
            }
            if paths.len() == MOST_DEPLOY_PATHS {
                return Err(DeployPathsError::TooMany(named(part)));
            }
            paths.push(path);
        }
        Ok(Self(paths))
    }

    /// The list from what is kept of it. One this release cannot read whole is empty, so every push deploys: a path left
    /// out of it could skip a push that should have.
    pub fn from_kept(kept: &[String]) -> Self {
        Self::parse(&kept.join(",")).ok().filter(|read| read.0 == kept).unwrap_or_default()
    }

    pub fn paths(&self) -> &[String] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether a push that changed `files` counts: a path names one of them that no `!` path does. With only `!` paths
    /// every file but those counts, and with none every push.
    pub fn counts(&self, files: &[impl AsRef<str>]) -> bool {
        let (out, named): (Vec<&String>, Vec<&String>) =
            self.0.iter().partition(|path| path.starts_with('!'));
        let on_the_list = |file: &str| {
            (named.is_empty() || named.iter().any(|path| names(path, file)))
                && !out.iter().filter_map(|path| path.strip_prefix('!')).any(|path| names(path, file))
        };
        self.is_empty() || files.iter().any(|file| on_the_list(file.as_ref()))
    }

    /// Why a push that changed nothing on the list since `commit` is skipped.
    pub fn skip_reason(&self, commit: &str) -> String {
        let quoted: Vec<String> = self.0.iter().take(NAMED).map(|path| format!("`{path}`")).collect();
        let more = match self.0.len().saturating_sub(NAMED) {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        let commit = commit.get(..7).unwrap_or(commit);
        format!("deploy paths: nothing changed under {}{more} since {commit}", quoted.join(", "))
    }
}

/// As [`DeployPaths::parse`] reads it.
impl fmt::Display for DeployPaths {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join(", "))
    }
}

/// One path as it is kept: without spaces around it or a `/` at its end. What it answers reads back as itself.
fn read(part: &str) -> Result<String, DeployPathsError> {
    let (out, path) = part.strip_prefix('!').map_or(("", part), |path| ("!", path.trim_start()));
    if path.is_empty() {
        return Err(DeployPathsError::Nothing(named(part)));
    }
    if path.starts_with('/') {
        return Err(DeployPathsError::Absolute(named(part)));
    }
    let path = path.strip_suffix('/').unwrap_or(path).trim_end();
    if out.len() + path.len() > LONGEST {
        return Err(DeployPathsError::TooLong(named(part)));
    }
    if path.contains(|c: char| c == '\\' || c.is_control()) {
        return Err(DeployPathsError::Character(named(part)));
    }
    if path.contains(['?', '{', '}']) {
        return Err(DeployPathsError::Pattern(named(part)));
    }
    if path.split('/').any(|folder| matches!(folder, "" | "." | ".." | ".git")) {
        return Err(DeployPathsError::Folder(named(part)));
    }
    Ok(format!("{out}{path}"))
}

/// A path that was refused, for its reason: on one line, and no longer than a line.
fn named(part: &str) -> String {
    let shown = part.chars().take(60).map(|c| if c.is_control() { '\u{fffd}' } else { c });
    shown.chain((part.chars().count() > 60).then_some('…')).collect()
}

/// Whether `path`, without its `!`, names `file`: as a pattern of the whole of it, or as a folder it is under. A folder
/// is the same with `/**` after it and without. One whose own name has a `*` is none: `packages/*` would be all below.
fn names(path: &str, file: &str) -> bool {
    let folder = path.strip_suffix("/**").unwrap_or(path);
    let is_folder = !folder.rsplit('/').next().unwrap_or(folder).contains('*');
    path_matches(path, file)
        || (is_folder && (path_matches(folder, file) || path_matches(&format!("{folder}/**"), file)))
}

#[cfg(test)]
#[path = "deploy_paths_tests.rs"]
mod tests;
