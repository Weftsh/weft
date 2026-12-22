//! The one way to a build's files: a folder of a checkout, judged against the checkout itself.
//!
//! The router runs as the user that can read the agent's settings and the server's keys, and everything a build leaves
//! may be a link its repository, its build command or its app made: a file, a folder, and just as well the output
//! directory, the project's root directory or a folder on the way to them. So a `BuildRoot` is made from the checkout,
//! which the agent alone makes, and the folder's path in it, and there is none for a folder whose real place is outside
//! the checkout. It holds that real place, found once: a folder swapped for a link later leads nowhere. Every read
//! judges the file it opened, by where the kernel says it is. Links that stay inside, as package managers make, are
//! followed.

use std::fs::{File, Metadata, OpenOptions};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};

/// A folder of one build, where its files are read from: nothing under it is read from anywhere else.
#[derive(Debug, Clone)]
pub struct BuildRoot {
    /// Where it really is, every link on the way followed.
    real: PathBuf,
}

impl BuildRoot {
    /// The folder `named` (empty for its top) of the build in `checkout`; `None` when it is not there, when it would
    /// step out (`..`, an absolute path), or when a link on the way leads out of the checkout.
    pub fn new(checkout: &Path, named: impl Into<PathBuf>) -> Option<Self> {
        let named = named.into();
        if !named.components().all(|part| matches!(part, Component::Normal(_))) {
            return None;
        }
        let real = checkout.join(&named).canonicalize().ok()?;
        let inside = real.is_dir() && real.starts_with(checkout.canonicalize().ok()?);
        inside.then_some(Self { real })
    }

    /// Where the folder really is: what a path in it is made from.
    pub fn path(&self) -> &Path {
        &self.real
    }

    /// Whether `path`'s real place, every link on the way followed, is under this folder.
    pub(crate) fn holds(&self, path: &Path) -> bool {
        path.canonicalize().is_ok_and(|path| path.starts_with(&self.real))
    }

    /// `found` opened, and what it is, when the file opened is a plain file under this folder: judged by where the
    /// kernel says the open file is (`/proc/self/fd`), not by the path before it was opened. It never waits on a pipe
    /// a build left.
    pub(crate) fn open(&self, found: &Path) -> Option<(File, Metadata)> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(found)
            .ok()?;
        let opened = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()?;
        let meta = file.metadata().ok()?;
        (meta.is_file() && opened.starts_with(&self.real)).then_some((file, meta))
    }

    /// The bytes of `found`, read only if the file opened is a plain file under this folder of `most` bytes at most:
    /// whatever is read whole says how much of the router's memory it may take. `FileBody` sends any length.
    pub(crate) async fn read(&self, found: &Path, most: usize) -> Option<Vec<u8>> {
        let (root, found) = (self.clone(), found.to_owned());
        let read = tokio::task::spawn_blocking(move || {
            let (file, meta) = root.open(&found)?;
            let len = usize::try_from(meta.len()).ok().filter(|len| *len <= most)?;
            let mut bytes = Vec::with_capacity(len);
            // No more than it held when it was measured: one still being written to may have grown since.
            file.take(meta.len()).read_to_end(&mut bytes).ok()?;
            Some(bytes)
        });
        read.await.ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use weft_testkit::TempDir;

    use super::*;

    /// A checkout holding `dist/page.html`, beside a secret outside it.
    fn build() -> (TempDir, PathBuf, PathBuf) {
        let dir = TempDir::new("router-build-root");
        let (checkout, outside) = (dir.path().join("rev_1"), dir.path().join("outside"));
        std::fs::create_dir_all(checkout.join("dist")).unwrap();
        std::fs::create_dir_all(outside.join("dist")).unwrap();
        std::fs::write(checkout.join("dist/page.html"), "page").unwrap();
        std::fs::write(outside.join("dist/page.html"), "WEFT_AGENT_TOKEN=x").unwrap();
        (dir, checkout, outside)
    }

    #[test]
    fn is_none_for_a_folder_that_is_or_goes_through_a_link_out_of_the_checkout() {
        let (_dir, checkout, outside) = build();
        assert!(BuildRoot::new(&checkout, "dist").is_some() && BuildRoot::new(&checkout, "").is_some());
        symlink(outside.join("dist"), checkout.join("out")).unwrap();
        symlink(&outside, checkout.join("way")).unwrap();
        symlink("/", checkout.join("host")).unwrap();
        symlink("..", checkout.join("up")).unwrap();
        for named in ["out", "way/dist", "host", "host/etc", "up", "up/outside/dist", "missing"] {
            assert!(BuildRoot::new(&checkout, named).is_none(), "{named}");
        }
        for named in ["../outside", "/etc", "dist/../../outside", "./dist"] {
            assert!(BuildRoot::new(&checkout, named).is_none(), "{named}");
        }
        assert!(BuildRoot::new(&checkout, "dist/page.html").is_none(), "a file is no folder");
    }

    #[test]
    fn reads_nothing_once_the_folder_is_swapped_for_a_link_out() {
        let (_dir, checkout, outside) = build();
        let root = BuildRoot::new(&checkout, "dist").unwrap();
        let page = root.path().join("page.html");
        assert!(root.open(&page).is_some() && root.holds(&page));
        std::fs::remove_dir_all(checkout.join("dist")).unwrap();
        symlink(outside.join("dist"), checkout.join("dist")).unwrap();
        assert!(root.open(&page).is_none(), "an app swapped its output directory after the root was made");
        assert!(!root.holds(&page));
    }

    #[tokio::test]
    async fn reads_no_more_of_a_file_than_it_may_hold() {
        let (_dir, checkout, _) = build();
        let root = BuildRoot::new(&checkout, "dist").unwrap();
        let page = root.path().join("page.html");
        assert_eq!(root.read(&page, 4).await.unwrap(), b"page");
        assert_eq!(root.read(&page, 3).await, None);
    }

    #[test]
    fn opens_a_pipe_a_build_left_without_waiting_and_refuses_it() {
        let (_dir, checkout, _) = build();
        let root = BuildRoot::new(&checkout, "dist").unwrap();
        let pipe = root.path().join("pipe.html");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        assert!(root.open(&pipe).is_none());
    }
}
