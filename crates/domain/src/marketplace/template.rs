//! One marketplace template: declarative metadata a curated service ships as, so follow-on PRs add
//! templates without changing the marketplace contract.

use std::fmt;

use super::backup::{BackupCapability, Sha256Hex};
use super::instance::ExportedEnv;
use crate::AppLimits;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a template id is 1 to 40 lowercase letters, digits and hyphens, starting with a letter")]
pub struct TemplateIdError;

/// Catalog id: `neon`, `valkey`, `svix`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TemplateId(String);

impl TemplateId {
    pub fn parse(id: &str) -> Result<Self, TemplateIdError> {
        let first = id.chars().next().ok_or(TemplateIdError)?;
        let allowed = id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if id.is_empty() || id.len() > 40 || !allowed || !first.is_ascii_lowercase() {
            return Err(TemplateIdError);
        }
        Ok(Self(id.to_owned()))
    }

    /// Built-in catalog id. Every call site passes a literal held valid by `marketplace_tests`.
    pub(super) fn for_catalog(id: &'static str) -> Self {
        Self(id.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TemplateId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// How the agent knows the service is ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthCheck {
    /// TCP connect on this container port.
    Tcp { port: u16 },
    /// HTTP GET on this path and port; any 2xx is healthy.
    Http { port: u16, path: &'static str },
}

/// A text with words in braces, as `{port}`, each of which stands for what only the one service knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pattern(pub &'static str);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the catalog's `{0}` has a word in braces that Weft does not know")]
pub struct UnknownWord(pub &'static str);

impl Pattern {
    /// The text with each word's value in its place. What a value holds is never read as a word.
    pub fn fill(self, words: &[(&str, &str)]) -> Result<String, UnknownWord> {
        let (mut text, mut rest) = (String::new(), self.0);
        while let Some((before, opened)) = rest.split_once('{') {
            let (word, after) = opened.split_once('}').ok_or(UnknownWord(self.0))?;
            let (_, value) = words.iter().find(|(known, _)| *known == word).ok_or(UnknownWord(self.0))?;
            text.push_str(before);
            text.push_str(value);
            rest = after;
        }
        text.push_str(rest);
        Ok(text)
    }
}

/// `command` with the dump's path where it says `{path}`: a list of words, which no shell reads.
pub fn filled(command: &[Pattern], path: &str) -> Result<Vec<String>, UnknownWord> {
    command.iter().map(|word| word.fill(&[("path", path)])).collect()
}

/// An environment variable of the service's own container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variable {
    pub name: &'static str,
    pub value: VariableValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableValue {
    Text(&'static str),
    /// The service's own password.
    Password,
}

/// A file put in the image's filesystem before its first start, with the folders above it. Everyone in the container may
/// read it and nobody runs it by itself: a script is named to `sh`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageFile {
    pub path: &'static str,
    pub contents: &'static str,
}

/// How a service is backed up and restored. Commands run in the running service, as its container's user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dumps {
    /// Writes a whole dump to `{path}`.
    pub write: &'static [Pattern],
    pub restore: RestoreBy,
}

/// The exit code of a restore's command that found no dump, once nothing of an earlier restore is left: `EX_NOINPUT`.
pub const NOTHING_TO_RESTORE: i32 = 66;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreBy {
    /// A command in the running service that puts the dump at `{path}` in the place of what is there, in one step: stopped
    /// at any point, the service has all of the old or all of the new. With no dump at `{path}` it removes what a restore
    /// that was stopped left, and then ends with `NOTHING_TO_RESTORE`: the only end that says all of it is gone.
    Run(&'static [Pattern]),
    /// The service starts on an empty data folder with the backup at this path, and reads it as it starts.
    StartAnew { backup_at: &'static str },
}

/// Container/image runtime the agent starts for an Available template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeSpec {
    /// OCI image reference, e.g. `postgres:16-alpine`.
    pub image: &'static str,
    /// Container port the service listens on. 1024 or higher (an app linked to one on a lower port would not start), no
    /// other template's and not one in `APP_PORTS`.
    pub port: u16,
    /// Runs in place of the image's ENTRYPOINT and CMD; empty keeps both.
    pub command: &'static [&'static str],
    pub health: HealthCheck,
    /// The folder in the container that its data is in: all that outlives the container.
    pub data: &'static str,
    pub variables: &'static [Variable],
    pub files: &'static [ImageFile],
    pub limits: AppLimits,
    /// `None` for a service that is not backed up.
    pub dumps: Option<Dumps>,
}

/// A config field the user may set at provision time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigField {
    pub key: &'static str,
    pub summary: &'static str,
    pub required: bool,
    pub default: Option<&'static str>,
}

/// An environment variable this template exports into a linked project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvExport {
    /// Name injected into the project, e.g. `DATABASE_URL`.
    pub name: &'static str,
    /// What the value is, for the catalog UI.
    pub summary: &'static str,
    /// Of `{host}`, `{port}` and `{password}`.
    pub value: Pattern,
}

/// How people sign in to a service at its own address over HTTPS: with the service's password, and this name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Door {
    pub sign_in_name: &'static str,
    /// The query parameter its program takes the same credentials in, if it has one.
    pub query_parameter: Option<&'static str>,
}

/// One curated service in the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceTemplate {
    pub id: TemplateId,
    pub name: &'static str,
    pub summary: &'static str,
    pub category: super::Category,
    pub status: super::TemplateStatus,
    /// Present when `status` is Available; absent for ComingSoon roadmap entries.
    pub runtime: Option<RuntimeSpec>,
    pub config: &'static [ConfigField],
    pub exports: &'static [EnvExport],
    pub backup: BackupCapability,
    /// Highlights a recommended default for its category.
    pub recommended: bool,
    /// Present when people reach the service over HTTPS, at an address of its own (`service_host`).
    pub door: Option<Door>,
    /// Whether a newer image of it opens the data an older one left.
    pub updates_in_place: bool,
    /// Whether it runs what somebody else wrote, so that a full disk stops it as it does an app.
    pub runs_commands: bool,
    /// A sentence on what of the person's a backup has in it, for whoever sets one up.
    pub backup_holds: Option<&'static str>,
}

impl ServiceTemplate {
    /// Whether the team can have one now: `Available`, and nothing it still lacks.
    pub fn can_be_provisioned(&self) -> bool {
        self.status == super::TemplateStatus::Available && self.lacks().is_empty()
    }

    /// Whether a service made with `image` could be updated to the one the template has now. One with no image written
    /// down runs the template's.
    pub fn has_newer_than(&self, image: Option<&str>) -> bool {
        let newest = self.runtime.as_ref().map(|runtime| runtime.image);
        self.updates_in_place && image.zip(newest).is_some_and(|(its, newest)| its != newest)
    }

    /// What it still lacks to be `Available`, of the conditions decision 0214 sets that can be read here. Changing the
    /// status alone makes nothing provisionable, and a test over the catalog fails.
    pub fn lacks(&self) -> Vec<&'static str> {
        let mut lacks = Vec::new();
        match &self.runtime {
            None => lacks.push("an image to run"),
            Some(runtime) if !runtime.is_pinned() => {
                lacks.push("its image pinned by digest (`name@sha256:...`)");
            }
            Some(_) => {}
        }
        let has_dumps = self.runtime.as_ref().is_some_and(|runtime| runtime.dumps.is_some());
        if self.backup != BackupCapability::NONE && !has_dumps {
            lacks.push("how it is backed up and restored");
        }
        lacks
    }

    /// What a link writes for a service of this template that answers at `host`.
    pub(super) fn exported(
        &self,
        host: &str,
        password: &str,
    ) -> impl Iterator<Item = Result<ExportedEnv, UnknownWord>> {
        // The container's own: the service is reached by name, not at a port of whichever server it is on.
        let port = self.runtime.as_ref().map(|runtime| runtime.port.to_string());
        self.exports.iter().map(move |export| {
            let mut words = vec![("host", host), ("password", password)];
            words.extend(port.as_deref().map(|port| ("port", port)));
            Ok(ExportedEnv { name: export.name.to_owned(), value: export.value.fill(&words)? })
        })
    }
}

impl RuntimeSpec {
    /// Whether the image is named by what it is: a tag is whatever its publisher, or whoever has the publisher's account,
    /// points it at next.
    fn is_pinned(&self) -> bool {
        self.image.split_once("@sha256:").is_some_and(|(_, digest)| Sha256Hex::parse(digest).is_some())
    }
}
