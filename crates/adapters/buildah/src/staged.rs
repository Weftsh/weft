//! Where an image's filesystem is written during `buildah build`: a folder of Weft's own, outside the checkout.
//!
//! The revision keeps the finished filesystem at `.weft-image/rootfs` in its checkout (decision 0077). Creating
//! that folder before `buildah build` would put it in the context when the context is the checkout itself, so a
//! Dockerfile that `COPY . .` (then prettier, eslint, tsc, …) would see Weft's own files and fail. And the checkout is
//! the repository's: it can commit `.weft-image`, or the `rootfs` in it, as a link to anywhere the agent's user may
//! write, where buildah would unpack the image. So the export goes to a fresh folder beside the checkout, and only
//! after the build succeeds is it moved into place, once whatever the repository left there is gone, a link as itself.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use weft_domain::ImageConfig;
use weft_ports::ImageBuildError;

/// The folder buildah exports into for this build, and how to leave the filesystem at the caller's path after.
pub(crate) struct StagedRootfs {
    /// Where buildah writes (`--output type=local,dest=…`), removed on drop where it is still there.
    export: PathBuf,
    /// Where the caller asked for the filesystem.
    rootfs: PathBuf,
}

impl StagedRootfs {
    /// Prepares a fresh export folder that is not in the checkout `rootfs` goes in, touching nothing in that.
    pub(crate) fn prepare(rootfs: &Path) -> Result<Self, ImageBuildError> {
        let beside = checkout(rootfs).unwrap_or(rootfs);
        let name = beside.file_name().and_then(|name| name.to_str()).unwrap_or("rootfs");
        // Only Weft writes beside a checkout. What an agent stopped mid-build left there of this one goes first.
        let staged = Self {
            export: beside.with_file_name(format!(".weft-image-out-{name}")),
            rootfs: rootfs.to_path_buf(),
        };
        staged
            .export
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| gone(&staged.export))
            .and_then(|()| std::fs::create_dir(&staged.export))
            .map_err(|e| unavailable(&staged.export, &e))?;
        Ok(staged)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.export
    }

    /// Moves the export to the caller's path, in place of whatever is there.
    pub(crate) fn install(self) -> Result<(), ImageBuildError> {
        // In a checkout, `.weft-image` is made anew: what the repository has of that name is not gone into.
        if let Some(folder) = checkout(&self.rootfs).and_then(|_| self.rootfs.parent()) {
            gone(folder).and_then(|()| std::fs::create_dir(folder)).map_err(|e| unavailable(folder, &e))?;
        }
        gone(&self.rootfs)
            .and_then(|()| std::fs::rename(&self.export, &self.rootfs))
            .map_err(|e| unavailable(&self.rootfs, &e))
    }
}

impl Drop for StagedRootfs {
    fn drop(&mut self) {
        let _ = gone(&self.export);
    }
}

/// The checkout `rootfs` is the image's filesystem of; none for a folder of Weft's own.
fn checkout(rootfs: &Path) -> Option<&Path> {
    let folders = Path::new(ImageConfig::ROOTFS);
    rootfs.ends_with(folders).then(|| rootfs.ancestors().nth(folders.components().count())).flatten()
}

/// Removes what is at `path`: a folder with all it holds, or a file or a link as itself, never what it leads to.
fn gone(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn unavailable(path: &Path, error: &std::io::Error) -> ImageBuildError {
    ImageBuildError::Unavailable(format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use weft_testkit::TempDir;

    fn names(folder: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(folder).unwrap();
        let mut names: Vec<String> =
            entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn replaces_a_rootfs_of_weft_s_own_whole() {
        let dir = TempDir::new("staged-outside");
        let rootfs = dir.path().join("rootfs");
        std::fs::create_dir_all(&rootfs).unwrap();
        std::fs::write(rootfs.join("old.txt"), "the image before").unwrap();
        let staged = StagedRootfs::prepare(&rootfs).unwrap();
        std::fs::write(staged.path().join("app.txt"), "from the image").unwrap();
        staged.install().unwrap();
        assert_eq!(names(&rootfs), ["app.txt"]);
        assert_eq!(names(dir.path()), ["rootfs"], "staging left behind");
    }

    #[test]
    fn stages_beside_the_checkout_and_touches_nothing_in_it_until_the_build_is_done() {
        let dir = TempDir::new("staged-inside");
        let checkout = dir.path().join("checkout");
        let rootfs = checkout.join(ImageConfig::ROOTFS);
        std::fs::create_dir_all(checkout.join("app")).unwrap();
        std::fs::write(checkout.join("app/Dockerfile"), "FROM scratch\n").unwrap();

        let staged = StagedRootfs::prepare(&rootfs).unwrap();
        assert_eq!(staged.path().parent(), Some(dir.path()), "beside the checkout, whatever the context is");
        assert_eq!(names(&checkout), ["app"], "nothing of Weft's in the build context");
        // What buildah would write:
        std::fs::write(staged.path().join("app.txt"), "from the image").unwrap();

        staged.install().unwrap();
        assert_eq!(std::fs::read_to_string(rootfs.join("app.txt")).unwrap(), "from the image");
        assert_eq!(names(dir.path()), ["checkout"], "staging left behind");
    }

    /// Whatever the repository has at either part of `.weft-image/rootfs`: a link, or a file.
    #[test]
    fn replaces_what_the_repository_left_there_and_follows_no_link() {
        for left in [".weft-image", ".weft-image/rootfs"] {
            let dir = TempDir::new("staged-link");
            let (checkout, victim) = (dir.path().join("checkout"), dir.path().join("victim"));
            std::fs::create_dir_all(victim.join("rootfs")).unwrap();
            std::fs::write(victim.join("rootfs/kept.txt"), "another project's").unwrap();
            let (link, rootfs) = (checkout.join(left), checkout.join(ImageConfig::ROOTFS));
            std::fs::create_dir_all(link.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(&victim, &link).unwrap();
            StagedRootfs::prepare(&rootfs).unwrap().install().unwrap();
            assert_eq!(
                (names(&victim), names(&victim.join("rootfs"))),
                (vec!["rootfs".into()], vec!["kept.txt".into()])
            );
            assert!(names(&rootfs).is_empty(), "{left}: the image is not where it runs from");
            std::fs::remove_dir_all(checkout.join(".weft-image")).unwrap();
            std::fs::write(checkout.join(".weft-image"), "a file").unwrap();
            StagedRootfs::prepare(&rootfs).unwrap().install().unwrap();
            assert!(rootfs.is_dir());
        }
    }

    #[test]
    fn drops_a_failed_build_s_export_without_touching_the_checkout() {
        let dir = TempDir::new("staged-drop");
        let checkout = dir.path().join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        let staged = StagedRootfs::prepare(&checkout.join(ImageConfig::ROOTFS)).unwrap();
        assert!(staged.path().is_dir());
        drop(staged);
        assert_eq!(names(dir.path()), ["checkout"], "a failed build must not leave the staging folder");
        assert!(names(&checkout).is_empty());
    }

    #[test]
    fn takes_nothing_an_earlier_agent_left_for_the_image() {
        let dir = TempDir::new("staged-left");
        let rootfs = dir.path().join("checkout").join(ImageConfig::ROOTFS);
        std::fs::create_dir_all(dir.path().join("checkout")).unwrap();
        let left = StagedRootfs::prepare(&rootfs).unwrap();
        std::fs::write(left.path().join("half.txt"), "of a build cut short").unwrap();
        std::mem::forget(left);
        let staged = StagedRootfs::prepare(&rootfs).unwrap();
        assert!(names(staged.path()).is_empty());
    }
}
