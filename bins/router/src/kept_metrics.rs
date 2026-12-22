//! Each project's minutes kept on the server (decision 0099): `<data>/metrics/<project>/<day>.jsonl`, a line per
//! deployment and minute, appended as each minute is handed over. Whenever a day's first file is made, every
//! project's files older than 14 days go, and a project's oldest days past 64 MB; a day whose own file has reached
//! that takes no more.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use weft_contracts::{KEPT_METRICS_DAYS, METRICS_DIR};
use weft_domain::ProjectId;

use crate::kept_minute::KeptMinute;

const DAY_MS: u64 = 24 * 60 * 60_000;

/// The most a project's minutes take on the server; its oldest days go first past it.
const MOST_BYTES: u64 = 64 * 1024 * 1024;

/// The minutes that could not be written, each with its project, and the first reason why.
#[derive(Debug)]
pub(crate) struct Missed {
    pub(crate) minutes: Vec<(String, KeptMinute)>,
    pub(crate) why: std::io::Error,
}

/// Appends each of `ended` to its project's file for its day, then sweeps if a day's file was made. A file that cannot
/// be written keeps no other project's minutes from theirs: its own are handed back.
pub(crate) fn keep(data_dir: &Path, ended: Vec<(String, KeptMinute)>, now_ms: u64) -> Result<(), Missed> {
    keep_within(data_dir, ended, now_ms, MOST_BYTES)
}

fn keep_within(
    data_dir: &Path,
    ended: Vec<(String, KeptMinute)>,
    now_ms: u64,
    most_bytes: u64,
) -> Result<(), Missed> {
    let mut lines: BTreeMap<PathBuf, (String, Vec<(String, KeptMinute)>)> = BTreeMap::new();
    for (project, minute) in ended {
        // A folder is only ever a project's id, whatever a routing table says.
        let Ok(id) = ProjectId::parse(&project) else { continue };
        let Ok(json) = serde_json::to_string(&minute) else { continue };
        let day = minute.minute - minute.minute % DAY_MS;
        let path = data_dir.join(METRICS_DIR).join(id.as_str()).join(format!("{day}.jsonl"));
        let (text, minutes) = lines.entry(path).or_default();
        text.push_str(&json);
        text.push('\n');
        minutes.push((project, minute));
    }
    let mut made = false;
    let mut missed: Option<Missed> = None;
    for (path, (text, minutes)) in lines {
        // The sweep never takes the newest day, so the day being written holds itself to the project's room.
        let there = std::fs::metadata(&path).map(|file| file.len());
        if there.as_ref().is_ok_and(|bytes| *bytes >= most_bytes) {
            continue;
        }
        let written = append(&path, &text);
        made |= there.is_err() && path.exists();
        if let Err(error) = written {
            let why = std::io::Error::new(error.kind(), format!("{}: {error}", path.display()));
            missed.get_or_insert(Missed { minutes: Vec::new(), why }).minutes.extend(minutes);
        }
    }
    if made {
        sweep(data_dir, now_ms);
    }
    missed.map_or(Ok(()), Err)
}

/// Adds `text` to the end of the file at `path`, or leaves the file as it was: half a line would spoil the next one too.
fn append(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    let before = file.metadata()?.len();
    let written = file.write_all(text.as_bytes());
    if written.is_err() {
        drop(file.set_len(before));
    }
    written
}

/// Removes every project's files older than `KEPT_METRICS_DAYS` at `now_ms`, and each project's oldest past
/// `MOST_BYTES`, never its newest.
fn sweep(data_dir: &Path, now_ms: u64) {
    sweep_within(data_dir, now_ms, MOST_BYTES);
}

fn sweep_within(data_dir: &Path, now_ms: u64, most_bytes: u64) {
    let oldest_kept = now_ms.saturating_sub(KEPT_METRICS_DAYS * DAY_MS);
    let Ok(projects) = std::fs::read_dir(data_dir.join(METRICS_DIR)) else { return };
    for project in projects.filter_map(Result::ok) {
        let mut days = files(&project.path());
        days.retain(|(day, path, _)| {
            let old = day.saturating_add(DAY_MS) <= oldest_kept;
            !(old && std::fs::remove_file(path).is_ok())
        });
        let mut total: u64 = days.iter().map(|(_, _, size)| size).sum();
        for (_, path, size) in days.iter().take(days.len().saturating_sub(1)) {
            if total <= most_bytes {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total = total.saturating_sub(*size);
            }
        }
    }
}

/// `project`'s minutes kept in the files of days that reach past `from_ms`. A line that is not a minute (the last,
/// while it is written) is left out.
pub(crate) fn read(data_dir: &Path, project: &ProjectId, from_ms: u64) -> Vec<KeptMinute> {
    let mut minutes = Vec::new();
    for (day, path, _) in files(&data_dir.join(METRICS_DIR).join(project.as_str())) {
        if day.saturating_add(DAY_MS) <= from_ms {
            continue;
        }
        let Ok(file) = std::fs::File::open(path) else { continue };
        let lines = std::io::BufReader::new(file).lines().map_while(Result::ok);
        minutes.extend(lines.filter_map(|line| serde_json::from_str::<KeptMinute>(&line).ok()));
    }
    minutes
}

/// The kept minutes of `files` and then those of `memory` that no file holds yet: memory is read first, so a minute
/// kept between the two reads is counted once. A line another router kept of the same minute (one that stopped part
/// way through it) is its count, not this one's, and both are counted.
pub(crate) fn together(files: Vec<KeptMinute>, memory: Vec<KeptMinute>) -> Vec<KeptMinute> {
    let kept: BTreeSet<(u64, &str, u64)> =
        files.iter().map(|m| (m.minute, m.revision.as_str(), m.by)).collect();
    let fresh: Vec<KeptMinute> =
        memory.into_iter().filter(|m| !kept.contains(&(m.minute, m.revision.as_str(), m.by))).collect();
    files.into_iter().chain(fresh).collect()
}

/// A project's day files, oldest first: each day's start, path and size; never a link.
fn files(dir: &Path) -> Vec<(u64, PathBuf, u64)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<(u64, PathBuf, u64)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let day = path.file_name()?.to_str()?.strip_suffix(".jsonl")?.parse::<u64>().ok()?;
            entry.file_type().ok().filter(std::fs::FileType::is_file)?;
            let size = entry.metadata().ok()?.len();
            Some((day, path, size))
        })
        .collect();
    files.sort();
    files
}

#[cfg(test)]
#[path = "kept_metrics_tests.rs"]
mod tests;
