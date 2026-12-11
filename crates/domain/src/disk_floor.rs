//! The floor of free disk each server keeps (decision 0185): 10% of the space and 5% of the inodes of the filesystem its
//! agent's data folder is on, by default, as Kubernetes' kubelet keeps one for a node. Under it, the agent frees the
//! builds it no longer routes, then stops the app whose folder grew most in what is short, if any grew; and nothing new
//! (a build, a one-off command, a command cron) starts.

use std::collections::BTreeMap;

/// The lowest and highest percent of the space a floor may keep free.
const LOWEST: u8 = 1;
const HIGHEST: u8 = 50;

/// The least of its disk a server keeps free: a percent of its space, and half that of its inodes, at least 1%.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskFloor {
    space: u8,
}

/// A floor that is not a percent from 1 to 50.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the disk floor is a percent of the disk from {LOWEST} to {HIGHEST}, like `10`: `{0}` is not")]
pub struct DiskFloorError(String);

impl DiskFloor {
    /// Kubelet's `nodefs.available<10%` and `nodefs.inodesFree<5%`.
    pub const DEFAULT: Self = Self { space: 10 };

    /// `10`, or `10%`.
    pub fn parse(text: &str) -> Result<Self, DiskFloorError> {
        let trimmed = text.trim();
        let number = trimmed.strip_suffix('%').unwrap_or(trimmed);
        match number.parse::<u8>() {
            Ok(space) if (LOWEST..=HIGHEST).contains(&space) => Ok(Self { space }),
            _ => Err(DiskFloorError(text.to_owned())),
        }
    }

    /// The percent of the space kept free.
    #[must_use]
    pub const fn space_percent(self) -> u8 {
        self.space
    }

    /// The percent of the inodes kept free: half the space's, at least 1.
    #[must_use]
    pub const fn files_percent(self) -> u8 {
        let half = self.space / 2;
        if half < LOWEST { LOWEST } else { half }
    }

    /// What is short on `disk`, its space before its inodes; `None` while both are above the floor. A filesystem that
    /// counts no inodes (btrfs says it has none) is never short of them.
    #[must_use]
    pub fn short(self, disk: &FreeDisk) -> Option<Short> {
        if below(disk.bytes_free, disk.bytes_total, self.space) {
            Some(Short::Space)
        } else if below(disk.files_free, disk.files_total, self.files_percent()) {
            Some(Short::Files)
        } else {
            None
        }
    }

    /// Why nothing new starts on `disk` while it is `short`, for the person whose build or command it was.
    #[must_use]
    pub fn refusal(self, disk: &FreeDisk, short: Short) -> String {
        let (free, keeps, of) = match short {
            Short::Space => (percent(disk.bytes_free, disk.bytes_total), self.space, "its space"),
            Short::Files => (percent(disk.files_free, disk.files_total), self.files_percent(), "its inodes"),
        };
        format!(
            "this server's disk is nearly full: {free}% of {of} is free, and it keeps {keeps}% free for the apps it \
             runs (decision 0185)"
        )
    }
}

impl Default for DiskFloor {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Whether `free` of `total` is under `floor` percent; never for a total of nothing.
fn below(free: u64, total: u64, floor: u8) -> bool {
    total > 0 && u128::from(free) * 100 < u128::from(total) * u128::from(floor)
}

/// `free` of `total` in whole percent, rounded down.
fn percent(free: u64, total: u64) -> u128 {
    u128::from(free) * 100 / u128::from(total.max(1))
}

/// A filesystem's free and whole space, in bytes, and inodes, as `statvfs` says them for a user that is not root.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FreeDisk {
    pub bytes_free: u64,
    pub bytes_total: u64,
    pub files_free: u64,
    pub files_total: u64,
}

/// What a disk under its floor is short of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Short {
    Space,
    Files,
}

/// What an app has written to its own folder since its build was kept there: every file changed since, its size and
/// how many, no folder left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Written {
    pub bytes: u64,
    pub files: u64,
}

impl Written {
    /// Counts one file of `bytes`.
    pub fn count(&mut self, bytes: u64) {
        self.files = self.files.saturating_add(1);
        self.bytes = self.bytes.saturating_add(bytes);
    }

    fn of(self, short: Short) -> u64 {
        match short {
            Short::Space => self.bytes,
            Short::Files => self.files,
        }
    }
}

/// Of the apps measured at two looks (`before`, then `now`), the one whose folder grew most in what is `short`, ties to
/// the first; none when none grew. An app measured at only one of them is not judged: one just woken or started has
/// written what it holds before, not since the last look.
#[must_use]
pub fn grew_most<'a, K: Ord>(
    before: &BTreeMap<K, Written>,
    now: &'a BTreeMap<K, Written>,
    short: Short,
) -> Option<&'a K> {
    let mut most: Option<(&K, u64)> = None;
    for (app, written) in now {
        let Some(was) = before.get(app) else { continue };
        let grew = written.of(short).saturating_sub(was.of(short));
        if grew > 0 && most.is_none_or(|(_, kept)| grew > kept) {
            most = Some((app, grew));
        }
    }
    most.map(|(app, _)| app)
}

#[cfg(test)]
#[path = "disk_floor_tests.rs"]
mod tests;
