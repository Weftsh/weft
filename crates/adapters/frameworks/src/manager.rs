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

/// What detection found: the manager, the `packageManager` that named it, and the `lockfileVersion` of the pnpm
/// lockfile beside it, which says which pnpm wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) manager: Manager,
    pub(crate) named: Option<String>,
    pub(crate) lockfile: Option<String>,
}

impl Manager {
    /// From `package.json`'s `packageManager` (Corepack's `pnpm@10.28.0`), else the lockfile, else, for an app in a
    /// folder of a workspace, the nearest folder above that has either, up to the repository's top (as Vercel reads a
    /// monorepo), else npm. With the `packageManager` it was read from, whose version is the one to fetch, and the
    /// pnpm lockfile's version.
    pub(crate) fn detect(field: Option<&str>, files: &dyn RepoFiles) -> Found {
        Self::said(field, files)
            .or_else(|| Self::locked(files))
            .or_else(|| files.parent().and_then(|above| Self::above(&*above)))
            .unwrap_or(Found { manager: Self::Npm, named: None, lockfile: None })
    }

    /// What a folder above the app says: its `package.json`'s `packageManager`, else its lockfile, else the next one up.
    fn above(files: &dyn RepoFiles) -> Option<Found> {
        let field = files
            .read(crate::package::FILE)
            .and_then(|bytes| crate::package::Package::parse(&bytes).ok())
            .and_then(|package| package.manager);
        Self::said(field.as_deref(), files)
            .or_else(|| Self::locked(files))
            .or_else(|| files.parent().and_then(|next| Self::above(&*next)))
    }

    /// The manager a folder's `packageManager` names, with the lockfile beside it.
    fn said(field: Option<&str>, files: &dyn RepoFiles) -> Option<Found> {
        let manager = field.and_then(Self::named)?;
        let lockfile = (manager == Self::Pnpm).then(|| pnpm_lockfile(files)).flatten();
        Some(Found { manager, named: field.map(str::to_owned), lockfile })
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
    fn locked(files: &dyn RepoFiles) -> Option<Found> {
        let manager = LOCKFILES.iter().find(|(file, _)| files.exists(file)).map(|(_, manager)| *manager)?;
        let lockfile = (manager == Self::Pnpm).then(|| pnpm_lockfile(files)).flatten();
        Some(Found { manager, named: None, lockfile })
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

/// `pnpm-lock.yaml`'s `lockfileVersion` (`'9.0'`), from the lines at its top.
fn pnpm_lockfile(files: &dyn RepoFiles) -> Option<String> {
    let bytes = files.read("pnpm-lock.yaml")?;
    let text = String::from_utf8_lossy(&bytes);
    text.lines()
        .take(8)
        .find_map(|line| line.strip_prefix("lockfileVersion:"))
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}
