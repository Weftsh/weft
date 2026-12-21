//! Where an image's filesystem is written during `buildah build`: never inside the Docker build context.
//!
//! The revision keeps the finished filesystem at `.weft-image/rootfs` under the checkout (decision 0077). Creating
//! that folder before `buildah build` would put it in the context when the context is the checkout itself, so a
//! Dockerfile that `COPY . .` (then prettier, eslint, tsc, …) would see Weft's own files and fail. Export goes to a
//! sibling folder first; only after the build succeeds is it moved into place.

use std::path::{Path, PathBuf};

use weft_ports::ImageBuildError;

/// The folder buildah exports into for this build, and how to leave the filesystem at the caller's path after.
pub(crate) struct StagedRootfs {
    /// Where buildah writes (`--output type=local,dest=…`).
    export: PathBuf,
    /// Where the caller asked for the filesystem; `None` when that is already `export`.
    final_rootfs: Option<PathBuf>,
    /// Parent of `export` when we made a staging directory of our own, removed after install or on drop if still
    /// there.
    staging_dir: Option<PathBuf>,
}

impl StagedRootfs {
    /// Prepares an export folder that is not inside `context`. Does not create anything under `context`.
    pub(crate) fn prepare(context: &Path, rootfs: &Path) -> Result<Self, ImageBuildError> {
        if !rootfs.starts_with(context) {
            std::fs::create_dir_all(rootfs)
                .map_err(|e| ImageBuildError::Unavailable(format!("{}: {e}", rootfs.display())))?;
            return Ok(Self { export: rootfs.to_path_buf(), final_rootfs: None, staging_dir: None });
        }
        let staging_dir = staging_dir_beside(context, rootfs);
        let export = staging_dir.join("rootfs");
        std::fs::create_dir_all(&export)
            .map_err(|e| ImageBuildError::Unavailable(format!("{}: {e}", export.display())))?;
        Ok(Self { export, final_rootfs: Some(rootfs.to_path_buf()), staging_dir: Some(staging_dir) })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.export
    }

    /// Moves the export into the caller's folder when it was staged outside the context.
    pub(crate) fn install(mut self) -> Result<(), ImageBuildError> {
        let Some(final_rootfs) = self.final_rootfs.take() else {
            self.staging_dir = None;
            return Ok(());
        };
        if let Some(parent) = final_rootfs.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| ImageBuildError::Unavailable(format!("{}: {e}", parent.display())))?;
        }
        let _ = std::fs::remove_dir_all(&final_rootfs);
        match std::fs::rename(&self.export, &final_rootfs) {
            Ok(()) => {
                if let Some(dir) = self.staging_dir.take() {
                    let _ = std::fs::remove_dir_all(dir);
                }
                Ok(())
            }
            Err(_) => {
                copy_tree(&self.export, &final_rootfs)
                    .map_err(|e| ImageBuildError::Unavailable(format!("{}: {e}", final_rootfs.display())))?;
                if let Some(dir) = self.staging_dir.take() {
                    let _ = std::fs::remove_dir_all(dir);
                } else {
                    let _ = std::fs::remove_dir_all(&self.export);
                }
                Ok(())
            }
        }
    }
}

impl Drop for StagedRootfs {
    fn drop(&mut self) {
        if let Some(dir) = self.staging_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// A sibling of the context (same filesystem as the checkout) named so it cannot collide with a project's own
/// files; falls back to the process temp directory when the context has no parent.
fn staging_dir_beside(context: &Path, rootfs: &Path) -> PathBuf {
    let tag = rootfs.file_name().and_then(|n| n.to_str()).unwrap_or("rootfs");
    let ctx = context.file_name().and_then(|n| n.to_str()).unwrap_or("context");
    let name = format!(".weft-image-out-{ctx}-{tag}-{}", std::process::id());
    match context.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
        _ => std::env::temp_dir().join(name),
    }
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(from, to).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use weft_testkit::TempDir;

    #[test]
    fn leaves_a_rootfs_outside_the_context_where_it_is() {
        let dir = TempDir::new("staged-outside");
        let context = dir.path().join("context");
        let rootfs = dir.path().join("rootfs");
        std::fs::create_dir_all(&context).unwrap();
        let staged = StagedRootfs::prepare(&context, &rootfs).unwrap();
        assert_eq!(staged.path(), rootfs.as_path());
        assert!(rootfs.is_dir());
        assert!(!context.join(".weft-image").exists());
        staged.install().unwrap();
        assert!(rootfs.is_dir());
    }

    #[test]
    fn stages_beside_the_context_when_the_rootfs_would_sit_inside_it() {
        let dir = TempDir::new("staged-inside");
        let context = dir.path().join("checkout");
        let rootfs = context.join(".weft-image/rootfs");
        std::fs::create_dir_all(&context).unwrap();
        std::fs::write(context.join("Dockerfile"), "FROM scratch\n").unwrap();

        let staged = StagedRootfs::prepare(&context, &rootfs).unwrap();
        assert!(
            !staged.path().starts_with(&context),
            "export {:?} must stay out of context {:?}",
            staged.path(),
            context
        );
        assert!(
            !context.join(".weft-image").exists(),
            "creating the export must not put .weft-image in the build context"
        );
        // What buildah would write:
        std::fs::write(staged.path().join("app.txt"), "from the image").unwrap();

        staged.install().unwrap();
        assert_eq!(std::fs::read_to_string(rootfs.join("app.txt")).unwrap(), "from the image");
        assert!(context.join(".weft-image/rootfs/app.txt").is_file());
        // Staging sibling is gone once installed.
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name())
            .filter(|n| n.to_string_lossy().starts_with(".weft-image-out-"))
            .collect();
        assert!(leftovers.is_empty(), "staging left behind: {leftovers:?}");
    }

    #[test]
    fn drops_a_failed_build_staging_dir_without_touching_the_context() {
        let dir = TempDir::new("staged-drop");
        let context = dir.path().join("checkout");
        let rootfs = context.join(".weft-image/rootfs");
        std::fs::create_dir_all(&context).unwrap();
        let staged = StagedRootfs::prepare(&context, &rootfs).unwrap();
        let staging = staged.path().parent().unwrap().to_path_buf();
        assert!(staging.is_dir());
        drop(staged);
        assert!(!staging.exists(), "a failed build must not leave the staging folder");
        assert!(!context.join(".weft-image").exists());
    }
}
