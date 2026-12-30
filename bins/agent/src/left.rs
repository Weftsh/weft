//! What the agent before this one left for it to take over (decision 2406): read in one place, before this one writes,
//! starts or stops anything. A file that is not there, or does not parse, says nothing. One that is there and cannot be
//! read stops the agent from starting: taken for nothing, it would be written over, and what it says is lost.

use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;

use super::app_set::AppSet;
use super::caller_ports::Callers;
use super::remembered::{self, Remembered};
use crate::services::ports::Ports;

/// What was left in a data folder. `read` is the only way to have it, and `Apps` is made from nothing else.
pub(crate) struct Left {
    pub(super) data_dir: PathBuf,
    pub(super) remembered: Remembered,
    pub(super) frozen: AppSet,
    pub(super) filled: AppSet,
    pub(super) callers: Callers,
    pub(super) services: Ports,
}

impl Left {
    /// What is in `data_dir`, or which file there cannot be read, why, and what a person can do. Writes nothing.
    pub(crate) fn read(data_dir: PathBuf) -> std::io::Result<Self> {
        Ok(Self {
            remembered: remembered::load(&data_dir)?,
            frozen: AppSet::load(&data_dir, "frozen.json")?,
            filled: AppSet::load(&data_dir, "filled-disk.json")?,
            callers: Callers::load(&data_dir)?,
            services: Ports::load(&data_dir)?,
            data_dir,
        })
    }
}

/// What the file at `path` holds, none if there is no such file; the error is what the agent ends with.
pub(crate) fn bytes(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    crate::kept_file::read_if_there(path).map_err(|reason| {
        let said = format!(
            "cannot read {}, which says what the agent before this one left: {reason}. This agent does not start, and \
             has changed nothing: mend the file, or remove it to start as if it had never been written",
            path.display()
        );
        std::io::Error::new(reason.kind(), said)
    })
}

/// The same, parsed: nothing where there is no such file, or it does not parse.
pub(super) fn parsed<T: DeserializeOwned + Default>(path: &Path) -> std::io::Result<T> {
    Ok(bytes(path)?.and_then(|held| serde_json::from_slice(&held).ok()).unwrap_or_default())
}

#[cfg(test)]
#[path = "left_tests.rs"]
mod tests;
