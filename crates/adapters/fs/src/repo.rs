//! `RepoFiles` over a checked-out repository on disk.
//!
//! A repository, or the build that ran in it, can leave links. One that stays inside the checkout is followed, as
//! git and the build followed it; one that leads out of it (to the agent's settings, say, which its user can read)
//! reads as missing, however it got there.

use std::fs::OpenOptions;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};

use weft_ports::RepoFiles;

/// A checkout, or a folder of one. Paths that would leave it (absolute, through `..`, or through a link) read as
/// missing; the folders above it are its parents, up to the checkout's top and no further.
#[derive(Debug, Clone)]
pub struct FsRepo {
    root: PathBuf,
    /// The checkout's top: the last parent.
    top: PathBuf,
}

impl FsRepo {
    /// A checkout, read from its top: it has no parent.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self { top: root.clone(), root }
    }

    /// The folder `folder` of the checkout at `checkout` (a monorepo's app), with the folders between them as its
    /// parents; a folder that is not in the checkout is read as a checkout of its own.
    pub fn within(checkout: &Path, folder: &Path) -> Self {
        let top = if folder.starts_with(checkout) { checkout } else { folder };
        Self { root: folder.to_path_buf(), top: top.to_path_buf() }
    }

    /// Where `path` really is, once every link on the way is followed, if that is inside the checkout.
    fn inside(&self, path: &str) -> Option<PathBuf> {
        let relative = Path::new(path);
        if !relative.components().all(|c| matches!(c, Component::Normal(_))) {
            return None;
        }
        let real = self.root.join(relative).canonicalize().ok()?;
        real.starts_with(self.root.canonicalize().ok()?).then_some(real)
    }
}

impl RepoFiles for FsRepo {
    /// Opened, then judged by what was opened (`/proc/self/fd`), so a link swapped in after the check is no way
    /// out; opened without waiting, so a pipe left in a file's place cannot hold the agent.
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let found = self.inside(path)?;
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(found)
            .ok()?;
        let opened = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()?;
        let still_inside = opened.starts_with(self.root.canonicalize().ok()?);
        if !still_inside || !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    fn exists(&self, path: &str) -> bool {
        self.inside(path).is_some()
    }

    fn list(&self, dir: &str) -> Vec<String> {
        let Some(dir) = self.inside(dir) else { return Vec::new() };
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }

    /// Each parent is judged as the folder it is, so a link in it that leads out of it reads as missing too.
    fn parent(&self) -> Option<Box<dyn RepoFiles + '_>> {
        let above = self.root.parent().filter(|_| self.root != self.top)?;
        above.starts_with(&self.top).then(|| {
            Box::new(Self { root: above.to_path_buf(), top: self.top.clone() }) as Box<dyn RepoFiles>
        })
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    #[test]
    fn reads_files_inside_the_checkout_and_nothing_outside_it() {
        let dir = TempDir::new("fs-repo");
        std::fs::create_dir_all(dir.path().join(".vercel/output")).unwrap();
        std::fs::write(dir.path().join("vercel.json"), "{}").unwrap();
        let repo = FsRepo::new(dir.path());
        assert_eq!(repo.read("vercel.json"), Some(b"{}".to_vec()));
        assert!(repo.exists(".vercel/output") && !repo.exists("missing"));
        assert_eq!(repo.read(".vercel/output"), None, "a directory is not a file");
        assert_eq!(repo.list(".vercel"), ["output"]);
        assert!(repo.list("../etc").is_empty(), "nothing outside the checkout");
        assert_eq!(repo.read("../etc/passwd"), None);
        assert_eq!(repo.read("/etc/passwd"), None);
    }

    #[test]
    fn reads_nothing_through_a_link_that_leaves_the_checkout() {
        let dir = TempDir::new("fs-repo-links");
        let outside = TempDir::new("fs-repo-outside");
        std::fs::write(outside.path().join("agent.env"), "WEFT_AGENT_TOKEN=not-yours").unwrap();
        let checkout = dir.path().join("checkout");
        std::fs::create_dir_all(checkout.join("app")).unwrap();
        std::fs::write(checkout.join("app/vercel.json"), "{}").unwrap();
        let link = |to: &Path, name: &str| std::os::unix::fs::symlink(to, checkout.join(name)).unwrap();
        link(&outside.path().join("agent.env"), "Dockerfile");
        link(outside.path(), "secrets");
        link(Path::new("/"), "host");
        link(Path::new("app/vercel.json"), "vercel.json");
        link(Path::new("app"), "web");
        let repo = FsRepo::new(&checkout);
        assert_eq!(repo.read("Dockerfile"), None, "a link to a file outside");
        assert_eq!(repo.read("secrets/agent.env"), None, "a link to a folder outside");
        assert_eq!(repo.read("host/etc/hostname"), None, "a link to the root");
        assert!(!repo.exists("Dockerfile") && !repo.exists("secrets/agent.env"));
        assert!(repo.list("secrets").is_empty() && repo.list("host").is_empty());
        assert_eq!(repo.read("vercel.json"), Some(b"{}".to_vec()), "a link that stays inside");
        assert_eq!(repo.read("web/vercel.json"), Some(b"{}".to_vec()));
        assert_eq!(repo.list("web"), ["vercel.json"]);
    }

    #[test]
    fn reads_the_folders_above_an_app_up_to_the_checkout_s_top_and_no_further() {
        let dir = TempDir::new("fs-repo-parents");
        let outside = TempDir::new("fs-repo-parents-outside");
        std::fs::write(outside.path().join("agent.env"), "WEFT_AGENT_TOKEN=not-yours").unwrap();
        std::fs::write(dir.path().join("beside.txt"), "beside the checkout").unwrap();
        let checkout = dir.path().join("checkout");
        std::fs::create_dir_all(checkout.join("apps/web")).unwrap();
        std::fs::write(checkout.join("pnpm-lock.yaml"), "lock").unwrap();
        std::fs::write(checkout.join("apps/web/package.json"), "{}").unwrap();
        std::os::unix::fs::symlink(outside.path().join("agent.env"), checkout.join("apps/package.json"))
            .unwrap();
        let web = FsRepo::within(&checkout, &checkout.join("apps/web"));
        assert_eq!(web.read("package.json"), Some(b"{}".to_vec()));
        assert_eq!(web.read("../../pnpm-lock.yaml"), None, "only through its parents");
        let apps = web.parent().expect("apps is above apps/web");
        assert_eq!(apps.read("package.json"), None, "a link in a parent that leaves the checkout");
        let top = apps.parent().expect("the top is above apps");
        assert_eq!(top.read("pnpm-lock.yaml"), Some(b"lock".to_vec()));
        assert!(top.parent().is_none(), "nothing above the checkout's top");
        assert!(FsRepo::new(&checkout).parent().is_none());
        let elsewhere = FsRepo::within(&checkout, outside.path());
        assert!(elsewhere.parent().is_none(), "a folder outside the checkout is a checkout of its own");
    }
}
