//! Reading a repository's deploy configuration, whatever host it was written for.

use weft_domain::{BuildHook, ConfigKind, DeploySpec, Preset, Transformed};

/// The most a file read from a checkout may be: far more than a lockfile or a build output's routes take. A build can
/// leave a file of any size where one is looked for, and what reads it is the agent, outside the build's memory limit.
pub const LARGEST_REPO_FILE: u64 = 32 << 20;

/// Files of one checked-out commit. Paths are relative to the repository root, with `/`.
pub trait RepoFiles {
    /// The file's bytes, or `None` if there is no such file.
    fn read(&self, path: &str) -> Option<Vec<u8>>;

    /// Whether `path` is an existing file or directory.
    fn exists(&self, path: &str) -> bool;

    /// The names of what is directly in the directory `dir`, sorted; empty for a directory that is not there.
    /// Only what reads a build's output needs it.
    fn list(&self, _dir: &str) -> Vec<String> {
        Vec::new()
    }

    /// The folder above this one, while it is still in the repository: where a workspace keeps what its apps share
    /// (the lockfile, `packageManager`) for an app in one of its folders. `None` at the repository's top.
    fn parent(&self) -> Option<Box<dyn RepoFiles + '_>> {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// The file is there but cannot be used: the deploy stops and says why, as the original host would.
    #[error("{file}: {message}")]
    Invalid { file: String, message: String },
}

/// One host's config format, read into a `DeploySpec`.
///
/// - `load` returns `Ok(None)` when the repository has no config of this kind.
/// - It never ignores a key silently: anything not applied becomes a `ConfigWarning` naming the key.
/// - A file that is present but malformed is an error that names the file.
pub trait ConfigSource {
    fn kind(&self) -> ConfigKind;

    fn load(&self, files: &dyn RepoFiles) -> Result<Option<DeploySpec>, ConfigError>;

    /// Reads this config format from a non-default relative `path` (such as a project's own
    /// `dockerfile_path`), when the format supports one.
    fn load_at(&self, _path: &str, _files: &dyn RepoFiles) -> Result<Option<DeploySpec>, ConfigError> {
        Ok(None)
    }
}

/// Framework detection: what a repository's `package.json`, lockfile and framework config say about how
/// to install, build and serve it (the last step of the config precedence).
///
/// - `detect` returns `Ok(None)` when the repository has no `package.json`: nothing to detect.
/// - `named` is the framework the deploy's own configuration names (`vercel.json`'s `framework`, `other`
///   for none): its preset is used, whatever the dependencies suggest.
/// - What will not work here (a framework set up for another host) is a warning that says what to change.
/// - A `package.json` that is not JSON is an error that names it.
/// - An app in a folder of a workspace uses the package manager the workspace names, or its lockfile says, in the
///   nearest folder above that says one, as Vercel reads a monorepo.
pub trait FrameworkDetector {
    fn detect(&self, files: &dyn RepoFiles, named: Option<&str>) -> Result<Option<Preset>, ConfigError>;

    /// The routes what Weft put in place for a build's `hook` left for them, once the build has run (decision 0147),
    /// with the source Vercel's routing would refuse, if any: none where it left nothing. They go before the routes of
    /// the build output the build left.
    fn hooked_routes(
        &self,
        _files: &dyn RepoFiles,
        _hook: BuildHook,
    ) -> Result<Option<Transformed>, ConfigError> {
        Ok(None)
    }
}
