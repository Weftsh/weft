//! What a service has on this server's disk, all of it in `<data>/services/<id>`: its image's filesystem and how that
//! runs (`image`), its data, whether it has listened or was given up, and the dumps it writes and reads.

use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use weft_application::ServiceKnown;
use weft_domain::{InvalidId, ServiceId};
use weft_folders::Folder;

const SERVICES: &str = "services";
/// There once the service has listened: its data is then somebody's, and no agent gives it up.
const LISTENED: &str = "listened";
/// Why the service was given up, there once it was: no agent starts it again.
const GIVEN_UP: &str = "given-up";

/// One service's folder, there or not. Only a service's id names one, so nothing else on the disk is ever made or
/// removed through it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ServiceFolder(PathBuf);

impl ServiceFolder {
    pub(crate) fn of(data_dir: &Path, id: &str) -> Result<Self, InvalidId> {
        Ok(Self(data_dir.join(SERVICES).join(ServiceId::parse(id)?.as_str())))
    }

    /// The ids of the services that have a folder here.
    pub(crate) fn all(data_dir: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(data_dir.join(SERVICES)).into_iter().flatten().flatten();
        let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
        names.filter(|name| ServiceId::parse(name).is_ok()).collect()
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

    /// Where a dump is on its way to the bucket or from it, beside the folder the container finds it in and out of its reach.
    pub(crate) fn sending(&self) -> PathBuf {
        self.0.join("sending")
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

    /// Writes down, for every agent after this one, that the service has listened: on the disk before it answers.
    pub(crate) fn note_listened(&self) -> Result<(), String> {
        if self.0.join(LISTENED).exists() {
            return Ok(());
        }
        Folder::open(&self.0)
            .and_then(|own| own.write(LISTENED, &[], None))
            .map_err(|e| format!("cannot write down that the service has listened: {e}"))
    }

    /// Writes down, for every agent after this one, that the service was given up and `why`: on the disk before it answers.
    pub(crate) fn note_given_up(&self, why: &str) -> Result<(), String> {
        std::fs::create_dir_all(&self.0)
            .and_then(|()| Folder::open(&self.0)?.write(GIVEN_UP, why.as_bytes(), None))
            .map_err(|e| format!("cannot write down that the service was given up: {e}"))
    }

    /// Why it was given up, if it was, or why that cannot be read: it may have been.
    pub(crate) fn given_up(&self) -> Result<Option<String>, String> {
        match std::fs::read(self.0.join(GIVEN_UP)) {
            Ok(why) => Ok(Some(String::from_utf8_lossy(&why).into_owned())),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("cannot read whether the service was given up: {error}")),
        }
    }

    /// What the agents before this one wrote down. Where it cannot be read whether it has listened, the service may hold
    /// somebody's data: it counts as one that has, which is never given up. One that surely has was not given up, whatever
    /// else can be read. Of any other, an error says that it may have been.
    pub(crate) fn known(&self) -> Result<ServiceKnown, String> {
        let has_listened = self.0.join(LISTENED).try_exists();
        match self.given_up() {
            Ok(Some(why)) => Ok(ServiceKnown::GivenUp(why)),
            Ok(None) if matches!(has_listened, Ok(false)) => Ok(ServiceKnown::NeverListened),
            Err(why) if !matches!(has_listened, Ok(true)) => Err(why),
            Ok(None) | Err(_) => Ok(ServiceKnown::Listened),
        }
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
