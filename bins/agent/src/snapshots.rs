//! Frozen apps' snapshots on this server's disk (decision 0052; `specs/tla/Snapshots.tla`). Each is an image
//! folder, `<data>/snapshots/<process>/`, under a folder only the agent's user may read (it is the app's memory,
//! which holds its variables), and a record beside it, `<process>.json`, written once the checkpoint has
//! finished. Only an image with a record is restored, and the record is taken away before the restore, so a
//! snapshot is restored once at most, whatever crashes. The record keeps the port the web process listened on:
//! it wakes on that port, and no other app is given it meanwhile.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::kept_file::read_if_there;

#[derive(Debug)]
pub(crate) struct Snapshots {
    dir: PathBuf,
}

/// That a process's image is whole, and the port it listened on.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Record {
    pub(crate) port: Option<u16>,
}

impl Snapshots {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self { dir: data_dir.join("snapshots") }
    }

    /// Where a process's image is kept.
    pub(crate) fn image(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }

    fn record(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    /// Makes the folder images go in, readable by the agent's user alone.
    pub(crate) fn prepare(&self) -> Result<(), String> {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&self.dir).map_err(|e| format!("cannot make {}: {e}", self.dir.display()))
    }

    /// Forgets a process's snapshot: its record first, so a crash between leaves an image nothing restores.
    pub(crate) fn discard(&self, id: &str) -> Result<(), String> {
        let gone = |done: std::io::Result<()>| match done {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("cannot remove the snapshot of {id}: {e}"))
            }
            _ => Ok(()),
        };
        gone(std::fs::remove_file(self.record(id)))?;
        gone(weft_folders::remove(&self.image(id)))
    }

    /// Records that a process's image is whole, with the port it listened on, written whole or not at all.
    pub(crate) fn keep(&self, id: &str, port: Option<u16>) -> Result<(), String> {
        let path = self.record(id);
        let temp = path.with_extension("json.tmp");
        let written = serde_json::to_vec(&Record { port })
            .map_err(std::io::Error::other)
            .and_then(|json| std::fs::write(&temp, json))
            .and_then(|()| std::fs::rename(&temp, &path));
        written.map_err(|e| format!("cannot record the snapshot of {id}: {e}"))
    }

    /// Takes a process's record away and returns it: none when there is none, or it does not parse. Why not, when it
    /// cannot be read, or cannot be taken away: a snapshot restored with its record still there could be restored again.
    pub(crate) fn take(&self, id: &str) -> Result<Option<Record>, String> {
        let path = self.record(id);
        let Some(bytes) = read_if_there(&path).map_err(|e| e.to_string())? else { return Ok(None) };
        std::fs::remove_file(&path).map_err(|e| format!("its record cannot be taken away: {e}"))?;
        Ok(serde_json::from_slice(&bytes).ok())
    }

    /// The ports frozen apps will wake on.
    pub(crate) fn ports(&self) -> BTreeSet<u16> {
        self.records().into_iter().filter_map(|id| self.port(&id)).collect()
    }

    /// The port in a process's record.
    pub(crate) fn port(&self, id: &str) -> Option<u16> {
        serde_json::from_slice::<Record>(&std::fs::read(self.record(id)).ok()?).ok()?.port
    }

    /// The processes with a record.
    fn records(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        entries
            .filter_map(|entry| entry.file_name().to_str()?.strip_suffix(".json").map(str::to_owned))
            .collect()
    }

    /// The processes whose id begins with `prefix` that have an image or a record.
    pub(crate) fn of(&self, prefix: &str) -> BTreeSet<String> {
        let entries = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
        let ids = names.map(|name| name.strip_suffix(".json").map(str::to_owned).unwrap_or(name));
        ids.filter(|id| id.starts_with(prefix)).collect()
    }

    /// Removes what nothing will restore: images with no record (a checkpoint cut short), and the snapshots of
    /// processes whose app is no longer frozen, each also `forget`ten where the runtime keeps one of its own; none of a
    /// process `busy` with a checkpoint or a restore of its own. What could not be removed, for the log.
    pub(crate) fn clean_up(
        &self,
        frozen: impl Fn(&str) -> bool,
        busy: impl Fn(&str) -> bool,
        forget: impl Fn(&str) -> Result<(), String>,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        let recorded: BTreeSet<String> = self.records().into_iter().collect();
        for id in recorded.iter().filter(|id| !frozen(id) && !busy(id)) {
            problems.extend(self.discard(id).err());
            problems.extend(forget(id).err());
        }
        let entries = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if busy(&name) {
                continue;
            }
            let image = entry.path().is_dir();
            let leftover = if image { !recorded.contains(&name) } else { name.ends_with(".tmp") };
            if leftover && let Err(e) = weft_folders::remove(&entry.path()) {
                problems.push(format!("cannot remove {}: {e}", entry.path().display()));
            }
            // An image with no record: a checkpoint cut short, whose snapshot the runtime may have finished.
            if leftover && image {
                problems.extend(forget(&name).err());
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weft_testkit::TempDir;

    fn image_in(snapshots: &Snapshots, id: &str) {
        std::fs::create_dir_all(snapshots.image(id)).unwrap();
        std::fs::write(snapshots.image(id).join("pages-1.img"), "memory").unwrap();
    }

    #[test]
    fn restores_a_snapshot_once_at_most() {
        let data = TempDir::new("agent-snapshots-once");
        let snapshots = Snapshots::new(data.path());
        snapshots.prepare().unwrap();
        image_in(&snapshots, "prj_1.rev_1.web");
        assert_eq!(snapshots.take("prj_1.rev_1.web"), Ok(None), "an image with no record is not whole");
        snapshots.keep("prj_1.rev_1.web", Some(12_345)).unwrap();
        assert_eq!(snapshots.ports(), BTreeSet::from([12_345]));
        assert_eq!(snapshots.take("prj_1.rev_1.web"), Ok(Some(Record { port: Some(12_345) })));
        assert_eq!(snapshots.take("prj_1.rev_1.web"), Ok(None), "taken twice");
        assert!(snapshots.ports().is_empty(), "a woken app's port is still held");
    }

    #[test]
    fn keeps_snapshots_where_only_the_agents_user_may_read_them() {
        use std::os::unix::fs::PermissionsExt;
        let data = TempDir::new("agent-snapshots-private");
        let snapshots = Snapshots::new(data.path());
        snapshots.prepare().unwrap();
        let mode = std::fs::metadata(data.path().join("snapshots")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn forgets_snapshots_nothing_will_restore() {
        let data = TempDir::new("agent-snapshots-clean");
        let snapshots = Snapshots::new(data.path());
        snapshots.prepare().unwrap();
        // Frozen, with a whole image: kept.
        image_in(&snapshots, "prj_1.rev_1.web");
        snapshots.keep("prj_1.rev_1.web", Some(12_345)).unwrap();
        // A checkpoint the agent crashed in: no record.
        image_in(&snapshots, "prj_1.rev_1.worker");
        // An app woken or no longer routed: not frozen.
        image_in(&snapshots, "prj_2.rev_1.web");
        snapshots.keep("prj_2.rev_1.web", Some(12_346)).unwrap();
        // A checkpoint or a restore under way.
        image_in(&snapshots, "prj_4.rev_1.web");
        std::fs::write(data.path().join("snapshots/prj_3.rev_1.web.json.tmp"), "{").unwrap();
        let forgotten = std::sync::Mutex::new(Vec::new());
        let forget = |id: &str| {
            forgotten.lock().unwrap().push(id.to_owned());
            Ok(())
        };
        let problems =
            snapshots.clean_up(|id| id.starts_with("prj_1."), |id| id.starts_with("prj_4."), forget);
        assert!(problems.is_empty(), "{problems:?}");
        let mut forgotten = forgotten.into_inner().unwrap();
        forgotten.sort();
        assert_eq!(
            forgotten,
            ["prj_1.rev_1.worker", "prj_2.rev_1.web"],
            "what the runtime keeps of each goes too"
        );
        let mut left: Vec<String> = std::fs::read_dir(data.path().join("snapshots"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["prj_1.rev_1.web", "prj_1.rev_1.web.json", "prj_4.rev_1.web"]);
        assert_eq!(snapshots.ports(), BTreeSet::from([12_345]));
    }
}
