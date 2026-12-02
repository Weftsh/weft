//! Which package manager a repository uses, and the commands it runs.

use weft_ports::RepoFiles;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Manager {
    Npm,
    Pnpm,
    Yarn,
    Bun,
}

/// Lockfiles in the order they are looked for.
const LOCKFILES: [(&str, Manager); 6] = [
    ("pnpm-lock.yaml", Manager::Pnpm),
    ("yarn.lock", Manager::Yarn),
    ("bun.lock", Manager::Bun),
    ("bun.lockb", Manager::Bun),
    ("package-lock.json", Manager::Npm),
    ("npm-shrinkwrap.json", Manager::Npm),
];

impl Manager {
    /// From `package.json`'s `packageManager` (Corepack's `pnpm@10.28.0`), else the lockfile, else npm.
    pub(crate) fn detect(field: Option<&str>, files: &dyn RepoFiles) -> Self {
        let named = field.and_then(|field| field.split('@').next()).and_then(|name| match name {
            "npm" => Some(Self::Npm),
            "pnpm" => Some(Self::Pnpm),
            "yarn" => Some(Self::Yarn),
            "bun" => Some(Self::Bun),
            _ => None,
        });
        named.unwrap_or_else(|| {
            LOCKFILES.iter().find(|(file, _)| files.exists(file)).map_or(Self::Npm, |(_, manager)| *manager)
        })
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
        }
    }

    /// The install command, as Vercel runs it.
    pub(crate) fn install(self) -> String {
        format!("{} install", self.name())
    }

    /// Runs one of `package.json`'s scripts.
    pub(crate) fn run(self, script: &str) -> String {
        format!("{} run {script}", self.name())
    }

    /// Runs a command installed by a dependency (`next build`).
    pub(crate) fn exec(self, command: &str) -> String {
        match self {
            Self::Npm => format!("npx {command}"),
            Self::Pnpm => format!("pnpm exec {command}"),
            Self::Yarn => format!("yarn {command}"),
            Self::Bun => format!("bunx {command}"),
        }
    }
}
