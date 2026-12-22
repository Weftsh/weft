//! Each project's whole log on this server (decision 0085): every line the control plane took from here, already
//! redacted, appended to `<data>/logs/<project>/<ms of its first line>.jsonl`, which the router answers to a grant the
//! control plane signs. A new file starts once the newest passes 16 MB; a project keeps 14 days and 256 MB at most,
//! the oldest files going first.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use weft_contracts::{AgentLogLine, WHOLE_LOG_DIR};
use weft_domain::{ProjectId, Timestamp};

/// How much a server keeps of each project's whole log.
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// Where a new file starts.
    file_bytes: u64,
    /// The most a project keeps.
    kept_bytes: u64,
    /// How long a project's lines are kept.
    kept_ms: u64,
}

/// The size is the one that what a process printed is held to while it waits to be sent, which joins the log after.
const LIMITS: Limits =
    Limits { file_bytes: 16 * 1024 * 1024, kept_bytes: weft_os::output::WAITING, kept_ms: 14 * 86_400_000 };

/// Appends `lines` to their projects' whole logs, then lets go of what is past keeping. A line whose project is not a
/// project's id is left out: it names a folder.
pub(crate) fn keep(data_dir: &Path, lines: &[AgentLogLine], now: Timestamp) -> std::io::Result<()> {
    keep_within(data_dir, lines, now, LIMITS)
}

fn keep_within(
    data_dir: &Path,
    lines: &[AgentLogLine],
    now: Timestamp,
    limits: Limits,
) -> std::io::Result<()> {
    let mut by_project: BTreeMap<&str, Vec<&AgentLogLine>> = BTreeMap::new();
    for line in lines.iter().filter(|line| ProjectId::parse(&line.project).is_ok()) {
        by_project.entry(line.project.as_str()).or_default().push(line);
    }
    for (project, lines) in by_project {
        let dir = data_dir.join(WHOLE_LOG_DIR).join(project);
        std::fs::create_dir_all(&dir)?;
        let files = files(&dir);
        let first = lines.first().map_or(now.as_millis(), |line| line.at);
        let path = match files.last() {
            Some((_, size, path)) if *size < limits.file_bytes => path.clone(),
            // The first line's time names the file, after the newest's (a clock gone back takes the next name).
            _ => dir.join(format!(
                "{}.jsonl",
                first.max(files.last().map_or(0, |(start, ..)| start.saturating_add(1)))
            )),
        };
        let mut text = Vec::new();
        for line in lines {
            serde_json::to_writer(&mut text, line).map_err(std::io::Error::other)?;
            text.push(b'\n');
        }
        std::fs::OpenOptions::new().create(true).append(true).open(&path)?.write_all(&text)?;
        let files = self::files(&dir);
        let sizes: Vec<(u64, u64)> = files.iter().map(|(start, size, _)| (*start, *size)).collect();
        for (_, _, old) in files.iter().take(past_keeping(&sizes, now.as_millis(), limits)) {
            std::fs::remove_file(old)?;
        }
    }
    Ok(())
}

/// A project's files, oldest first: when each one's first line was written, its size, and where it is.
fn files(dir: &Path) -> Vec<(u64, u64, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<(u64, u64, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let start = path.file_name()?.to_str()?.strip_suffix(".jsonl")?.parse::<u64>().ok()?;
            let meta = entry.metadata().ok().filter(std::fs::Metadata::is_file)?;
            Some((start, meta.len(), path))
        })
        .collect();
    files.sort();
    files
}

/// How many of a project's oldest files (each its first line's time and its size, oldest first) are past keeping at
/// `now`: those all of whose lines are older than the limits keep, which the next file's start says, and the oldest
/// while the rest come to more than the limits keep. The newest file is always kept.
fn past_keeping(files: &[(u64, u64)], now: u64, limits: Limits) -> usize {
    let mut total: u64 = files.iter().map(|(_, size)| size).sum();
    let mut gone = 0;
    for pair in files.windows(2) {
        let [(_, size), (next, _)] = pair else { break };
        if total <= limits.kept_bytes && now.saturating_sub(*next) <= limits.kept_ms {
            break;
        }
        total = total.saturating_sub(*size);
        gone += 1;
    }
    gone
}

#[cfg(test)]
#[path = "whole_log_tests.rs"]
mod tests;
