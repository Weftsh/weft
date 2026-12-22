//! A project's own build settings (decision 0098): the install command, build command, output directory,
//! development command, Dockerfile path and Node version set on the project. The repository's configuration wins
//! setting by setting, and the framework's preset fills what both leave unset. A custom `dockerfile_path` builds that
//! relative Dockerfile with the project's directory as build context; `none` skips any root `Dockerfile` and
//! runs native framework detection. A `node_version` overrides `engines.node`, `.nvmrc` and `.node-version`; with
//! none of those and no override, Weft uses Node 22 LTS (decision 0090).

use serde::{Deserialize, Serialize};

use crate::deploy_spec::DeploySpec;
use crate::output_directory::OutputDirectory;
use crate::project::RootDirectory;
use crate::toolchain::{DEFAULT_NODE_MAJOR, NodeAsk};

/// The longest command a project may set, in characters.
pub const MOST_COMMAND_CHARS: usize = 1024;

/// The longest relative Dockerfile path a project may set, in characters.
pub const MOST_DOCKERFILE_CHARS: usize = 256;

/// The longest Node version string a project may set, in characters.
pub const MOST_NODE_VERSION_CHARS: usize = 64;

/// Value for `dockerfile_path` that disables root `Dockerfile` detection and runs native framework detection.
pub const DOCKERFILE_NONE: &str = "none";

/// Value for `node_version` that clears a project's override back to auto-detect (repo pin, else Node 22 LTS).
pub const NODE_VERSION_AUTO: &str = "auto";

/// The Dockerfile path of a project whose build settings this release cannot read.
const UNREADABLE_SETTINGS: &str = "(build settings that cannot be read: set them again)";

/// The settings a project sets for its builds, each set or not.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectBuild {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_command: Option<String>,
    /// A directory inside the project's own, as `RootDirectory` reads one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_directory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev_command: Option<String>,
    /// A relative Dockerfile path inside the project (such as `ci_cd/Dockerfile`), or `none` to skip root
    /// `Dockerfile` auto-detection and run native framework detection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dockerfile_path: Option<String>,
    /// Node version for builds and the app: an npm range (`20`, `22.x`, `22.14.0`, `lts/*`), which wins over
    /// `engines.node`, `.nvmrc` and `.node-version`. Absent: those repo pins, else Node 22 LTS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_version: Option<String>,
}

/// One of a project's build settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildSetting {
    Install,
    Build,
    Output,
    Dev,
    Dockerfile,
    Node,
}

impl BuildSetting {
    pub const ALL: [Self; 6] =
        [Self::Install, Self::Build, Self::Output, Self::Dev, Self::Dockerfile, Self::Node];

    /// As `vercel.json` and Vercel's API name it, or Weft's own key for Node.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Install => "installCommand",
            Self::Build => "buildCommand",
            Self::Output => "outputDirectory",
            Self::Dev => "devCommand",
            Self::Dockerfile => "dockerfilePath",
            Self::Node => "nodeVersion",
        }
    }

    /// As people name it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Install => "install command",
            Self::Build => "build command",
            Self::Output => "output directory",
            Self::Dev => "development command",
            Self::Dockerfile => "Dockerfile path",
            Self::Node => "Node version",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectBuildError {
    #[error("the {0} is one line of at most 1024 characters")]
    Command(&'static str),
    #[error("the output directory must be a directory inside the project's, such as dist: `{0}` is not")]
    Output(String),
    #[error(
        "the Dockerfile path must be a relative file path inside the project (such as ci_cd/Dockerfile) or `none`: `{0}` is not"
    )]
    Dockerfile(String),
    #[error(
        "`{0}` ends in `.in`, the name of a template that is put through a preprocessor first: Weft builds a finished Dockerfile, such as ci_cd/Dockerfile"
    )]
    DockerfileTemplate(String),
    #[error(
        "the Node version must be a Node release or range (`{DEFAULT_NODE_MAJOR}`, `22.x`, `22.14.0`, `lts/*`) or `auto` to clear it: `{0}` is not"
    )]
    Node(String),
}

/// Validates a non-empty, trimmed `dockerfile_path`: either `none` (case-insensitive, normalized to `none`) or
/// a clean relative file path inside the project with no leading/trailing slashes, empty segments, `.`, `..`,
/// backslashes, `.git`, or control characters. Not one that ends in `.in`: buildah puts such a file through the C
/// preprocessor, whose `#include` reads any file of the server the agent can (its own token's among them) into the
/// build's log.
fn check_dockerfile_path(value: &str) -> Result<String, ProjectBuildError> {
    if value.eq_ignore_ascii_case(DOCKERFILE_NONE) {
        return Ok(DOCKERFILE_NONE.to_owned());
    }
    let bad = || ProjectBuildError::Dockerfile(value.to_owned());
    if value.len() > MOST_DOCKERFILE_CHARS
        || value.starts_with('/')
        || value.ends_with('/')
        || value.contains('\\')
        || value.chars().any(char::is_control)
    {
        return Err(bad());
    }
    if value.ends_with(".in") {
        return Err(ProjectBuildError::DockerfileTemplate(value.to_owned()));
    }
    for segment in value.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." || segment == ".git" {
            return Err(bad());
        }
    }
    Ok(value.to_owned())
}

/// Validates a non-empty, trimmed `node_version` as `NodeAsk` reads one. `auto` is handled by [`ProjectBuild::set`].
fn check_node_version(value: &str) -> Result<String, ProjectBuildError> {
    let bad = || ProjectBuildError::Node(value.to_owned());
    if value.len() > MOST_NODE_VERSION_CHARS || value.chars().any(char::is_control) {
        return Err(bad());
    }
    NodeAsk::parse(value, "node_version").map_err(|_| bad())?;
    Ok(value.to_owned())
}

impl ProjectBuild {
    /// Stands for settings kept in words this release cannot read: a Dockerfile no repository has, which a deploy looks
    /// for, does not find and says so. With no settings in their place, a project built from its Dockerfile would be
    /// built another way, or have its source served.
    pub fn unreadable() -> Self {
        Self { dockerfile_path: Some(UNREADABLE_SETTINGS.to_owned()), ..Self::default() }
    }

    /// Whether it sets nothing.
    pub fn is_empty(&self) -> bool {
        BuildSetting::ALL.iter().all(|setting| self.get(*setting).is_none())
    }

    /// Whether any framework/command build setting (other than `dockerfile_path` and `node_version`) is set.
    pub fn has_command_settings(&self) -> bool {
        self.install_command.is_some()
            || self.build_command.is_some()
            || self.output_directory.is_some()
            || self.dev_command.is_some()
    }

    /// Whether root `Dockerfile` detection is explicitly disabled (`dockerfile_path == "none"`).
    pub fn dockerfile_disabled(&self) -> bool {
        self.dockerfile_path.as_deref() == Some(DOCKERFILE_NONE)
    }

    /// The custom relative Dockerfile path, when set to a path rather than `none`.
    pub fn custom_dockerfile(&self) -> Option<&str> {
        self.dockerfile_path.as_deref().filter(|path| *path != DOCKERFILE_NONE)
    }

    /// The Node the project asks for, when it sets `node_version`. Always parses: [`set`](Self::set) checked it.
    pub fn node_ask(&self) -> Option<NodeAsk> {
        self.node_version.as_deref().and_then(|text| NodeAsk::parse(text, "node_version").ok())
    }

    pub fn get(&self, setting: BuildSetting) -> Option<&str> {
        match setting {
            BuildSetting::Install => self.install_command.as_deref(),
            BuildSetting::Build => self.build_command.as_deref(),
            BuildSetting::Output => self.output_directory.as_deref(),
            BuildSetting::Dev => self.dev_command.as_deref(),
            BuildSetting::Dockerfile => self.dockerfile_path.as_deref(),
            BuildSetting::Node => self.node_version.as_deref(),
        }
    }

    fn slot(&mut self, setting: BuildSetting) -> &mut Option<String> {
        match setting {
            BuildSetting::Install => &mut self.install_command,
            BuildSetting::Build => &mut self.build_command,
            BuildSetting::Output => &mut self.output_directory,
            BuildSetting::Dev => &mut self.dev_command,
            BuildSetting::Dockerfile => &mut self.dockerfile_path,
            BuildSetting::Node => &mut self.node_version,
        }
    }

    /// Sets `setting` to `value`, checked: a command is one line of at most 1024 characters, the output
    /// directory a directory inside the project's, the Dockerfile path a relative file path inside the
    /// project or `none`, and the Node version a release or range (`NodeAsk`) or `auto` to clear it. An empty
    /// value (or only spaces) clears it.
    pub fn set(&mut self, setting: BuildSetting, value: &str) -> Result<(), ProjectBuildError> {
        let value = value.trim();
        let checked = if value.is_empty() {
            None
        } else if setting == BuildSetting::Output {
            // `.` is the project's directory itself, which serves what it holds.
            let inside =
                RootDirectory::parse(value).map_err(|_| ProjectBuildError::Output(value.to_owned()))?;
            Some(inside.map_or_else(|| ".".to_owned(), |dir| dir.to_string()))
        } else if setting == BuildSetting::Dockerfile {
            Some(check_dockerfile_path(value)?)
        } else if setting == BuildSetting::Node {
            if value.eq_ignore_ascii_case(NODE_VERSION_AUTO) {
                None
            } else {
                Some(check_node_version(value)?)
            }
        } else if value.chars().count() > MOST_COMMAND_CHARS || value.chars().any(char::is_control) {
            return Err(ProjectBuildError::Command(setting.words()));
        } else {
            Some(value.to_owned())
        };
        *self.slot(setting) = checked;
        Ok(())
    }
}

impl DeploySpec {
    /// Fills each build setting the repository's configuration left unset from the project's own, before the
    /// framework's preset fills the rest (decision 0098). Each project setting the configuration sets otherwise is
    /// named in a warning, so none is passed over silently. The output directory is filled only when the deploy
    /// chose neither files to serve nor an app to run. `dockerfile_path` and `node_version` are applied elsewhere:
    /// the former when the deploy is resolved, the latter onto the toolchain ask after detection.
    pub fn fill_from_project(&mut self, project: &ProjectBuild) {
        let runs_an_app = self.web().is_some();
        let file = self.source.file();
        let mut passed_over = Vec::new();
        let mut output = self.build.output_directory.take().map(String::from);
        for setting in BuildSetting::ALL {
            if matches!(setting, BuildSetting::Dockerfile | BuildSetting::Node) {
                continue;
            }
            let Some(theirs) = project.get(setting) else { continue };
            let mine = match setting {
                BuildSetting::Install => &mut self.build.install_command,
                BuildSetting::Build => &mut self.build.build_command,
                BuildSetting::Output => &mut output,
                BuildSetting::Dev => &mut self.build.dev_command,
                BuildSetting::Dockerfile | BuildSetting::Node => continue,
            };
            match mine {
                None if setting == BuildSetting::Output && runs_an_app => passed_over.push((
                    "web",
                    format!("runs an app, so the project's output directory `{theirs}` is not served"),
                )),
                None => *mine = Some(theirs.to_owned()),
                Some(own) if own.as_str() != theirs => passed_over.push((
                    setting.key(),
                    format!("set here, so the project's {} `{theirs}` is not used", setting.words()),
                )),
                Some(_) => {}
            }
        }
        self.build.output_directory = output.map(OutputDirectory::from);
        for (key, message) in passed_over {
            self.warn(file, key, &message);
        }
    }
}

#[cfg(test)]
#[path = "project_build_tests.rs"]
mod tests;
