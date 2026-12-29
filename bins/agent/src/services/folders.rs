//! What a service has on this server's disk, all of it in `<data>/services/<id>`: its image's filesystem and how that
//! runs (`image`), its data, and the dumps it writes and reads.

use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use weft_domain::{InvalidId, ServiceId};

/// One service's folder, there or not. Only a service's id names one, so nothing else on the disk is ever made or
/// removed through it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ServiceFolder(PathBuf);

impl ServiceFolder {
    pub(crate) fn of(data_dir: &Path, id: &str) -> Result<Self, InvalidId> {
        Ok(Self(data_dir.join("services").join(ServiceId::parse(id)?.as_str())))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// The filesystem of the image it runs.
    pub(crate) fn rootfs(&self) -> PathBuf {
        self.0.join("rootfs")
    }

    /// What outlives its container: the database.
    pub(crate) fn data(&self) -> PathBuf {
        self.0.join("data")
    }

    pub(crate) fn dumps(&self) -> PathBuf {
        self.0.join("dumps")
    }

    /// Makes the folders for its data and its dumps, for the agent's user alone, where they are not there yet. What is
    /// there is left as it is.
    pub(crate) fn make(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.0).map_err(|e| format!("cannot make the service's folder: {e}"))?;
        for folder in [self.data(), self.dumps()] {
            match std::fs::DirBuilder::new().mode(0o700).create(&folder) {
                Err(error) if error.kind() == ErrorKind::AlreadyExists && is_folder(&folder) => {}
                made => made.map_err(|e| format!("cannot make {}: {e}", folder.display()))?,
            }
        }
        Ok(())
    }

    /// Removes the service's whole folder, its data with it: only for a service that was deleted (decision 2051), once
    /// its container is gone. It answers once nothing of it is left, also after a power cut; nothing there is no error.
    pub(crate) fn remove(&self) -> Result<(), String> {
        let gone =
            weft_folders::remove(&self.0).and_then(|()| match self.0.parent().map(std::fs::File::open) {
                Some(Ok(services)) => services.sync_all(),
                Some(Err(error)) if error.kind() != ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            });
        gone.map_err(|e| format!("cannot remove the service's folder: {e}"))
    }
}

/// Whether a folder is at `path` itself, and not a link to one.
fn is_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|found| found.is_dir())
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
