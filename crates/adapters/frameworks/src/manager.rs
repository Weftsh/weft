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
    /// From `package.json`'s `packageManager` (Corepack's `pnpm@10.28.0`), else the lockfile, else, for an app in a
    /// folder of a workspace, the nearest folder above that has either, up to the repository's top (as Vercel reads a
    /// monorepo), else npm. With the `packageManager` it was read from, whose version is the one to fetch.
    pub(crate) fn detect(field: Option<&str>, files: &dyn RepoFiles) -> (Self, Option<String>) {
        if let Some(named) = field.and_then(Self::named) {
            return (named, field.map(str::to_owned));
        }
        Self::locked(files)
            .map(|locked| (locked, None))
            .or_else(|| files.parent().and_then(|above| Self::above(&*above)))
            .unwrap_or((Self::Npm, None))
    }

    /// What a folder above the app says: its `package.json`'s `packageManager`, else its lockfile, else the next one up.
    fn above(files: &dyn RepoFiles) -> Option<(Self, Option<String>)> {
        let field = files
            .read(crate::package::FILE)
            .and_then(|bytes| crate::package::Package::parse(&bytes).ok())
            .and_then(|package| package.manager);
        if let Some(named) = field.as_deref().and_then(Self::named) {
            return Some((named, field));
        }
        Self::locked(files)
            .map(|locked| (locked, None))
            .or_else(|| files.parent().and_then(|next| Self::above(&*next)))
    }

    /// The manager Corepack's `packageManager` names.
    fn named(field: &str) -> Option<Self> {
        match field.split('@').next()? {
            "npm" => Some(Self::Npm),
            "pnpm" => Some(Self::Pnpm),
            "yarn" => Some(Self::Yarn),
            "bun" => Some(Self::Bun),
            _ => None,
        }
    }

    /// The manager a lockfile in this folder belongs to.
    fn locked(files: &dyn RepoFiles) -> Option<Self> {
        LOCKFILES.iter().find(|(file, _)| files.exists(file)).map(|(_, manager)| *manager)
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
