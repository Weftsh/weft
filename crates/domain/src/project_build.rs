//! A project's own build settings (decision 0098): the install command, build command, output directory and
//! development command set on the project, as Vercel's dashboard sets them. The repository's configuration wins
//! setting by setting, and the framework's preset fills what both leave unset.

use serde::{Deserialize, Serialize};

use crate::deploy_spec::DeploySpec;
use crate::project::RootDirectory;

/// The longest command a project may set, in characters.
pub const MOST_COMMAND_CHARS: usize = 1024;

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
}

/// One of a project's build settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildSetting {
    Install,
    Build,
    Output,
    Dev,
}

impl BuildSetting {
    pub const ALL: [Self; 4] = [Self::Install, Self::Build, Self::Output, Self::Dev];

    /// As `vercel.json` and Vercel's API name it.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Install => "installCommand",
            Self::Build => "buildCommand",
            Self::Output => "outputDirectory",
            Self::Dev => "devCommand",
        }
    }

    /// As people name it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Install => "install command",
            Self::Build => "build command",
            Self::Output => "output directory",
            Self::Dev => "development command",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectBuildError {
    #[error("the {0} is one line of at most 1024 characters")]
    Command(&'static str),
    #[error("the output directory must be a directory inside the project's, such as dist: `{0}` is not")]
    Output(String),
}

impl ProjectBuild {
    /// Whether it sets nothing.
    pub fn is_empty(&self) -> bool {
        BuildSetting::ALL.iter().all(|setting| self.get(*setting).is_none())
    }

    pub fn get(&self, setting: BuildSetting) -> Option<&str> {
        match setting {
            BuildSetting::Install => self.install_command.as_deref(),
            BuildSetting::Build => self.build_command.as_deref(),
            BuildSetting::Output => self.output_directory.as_deref(),
            BuildSetting::Dev => self.dev_command.as_deref(),
        }
    }

    fn slot(&mut self, setting: BuildSetting) -> &mut Option<String> {
        match setting {
            BuildSetting::Install => &mut self.install_command,
            BuildSetting::Build => &mut self.build_command,
            BuildSetting::Output => &mut self.output_directory,
            BuildSetting::Dev => &mut self.dev_command,
        }
    }

    /// Sets `setting` to `value`, checked: a command is one line of at most 1024 characters, and the output
    /// directory a directory inside the project's. An empty value (or only spaces) clears it.
    pub fn set(&mut self, setting: BuildSetting, value: &str) -> Result<(), ProjectBuildError> {
        let value = value.trim();
        let checked = if value.is_empty() {
            None
        } else if setting == BuildSetting::Output {
            // `.` is the project's directory itself, which serves what it holds.
            let inside =
                RootDirectory::parse(value).map_err(|_| ProjectBuildError::Output(value.to_owned()))?;
            Some(inside.map_or_else(|| ".".to_owned(), |dir| dir.to_string()))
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
    /// chose neither files to serve nor an app to run.
    pub fn fill_from_project(&mut self, project: &ProjectBuild) {
        let runs_an_app = self.web().is_some();
        let file = self.source.file();
        let mut passed_over = Vec::new();
        for setting in BuildSetting::ALL {
            let Some(theirs) = project.get(setting) else { continue };
            let mine = match setting {
                BuildSetting::Install => &mut self.build.install_command,
                BuildSetting::Build => &mut self.build.build_command,
                BuildSetting::Output => &mut self.build.output_directory,
                BuildSetting::Dev => &mut self.build.dev_command,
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
        for (key, message) in passed_over {
            self.warn(file, key, &message);
        }
    }
}

#[cfg(test)]
#[path = "project_build_tests.rs"]
mod tests;
