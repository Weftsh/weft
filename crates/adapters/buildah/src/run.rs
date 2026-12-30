//! Runs buildah with a time limit, everything it prints added to the build's log in the order it was printed.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use weft_os::output::{TAIL, ending};
use weft_os::{Signal, signal_group};

pub(crate) struct Outcome {
    pub(crate) succeeded: bool,
    pub(crate) timed_out: bool,
    /// The end of what it printed.
    pub(crate) tail: String,
}

/// Where what is printed goes.
pub(crate) struct Printed<'a> {
    /// The build's log, which the program behind the wall opens for itself (`wall.sh`).
    pub(crate) log: &'a Path,
    /// What the wall has to say for itself, which is no part of the build.
    pub(crate) errors: &'a Path,
}

/// The time a build has, which its images and buildah itself share.
pub(crate) struct Limit {
    pub(crate) whole: Duration,
    /// How much of it is over.
    pub(crate) spent: Box<dyn Fn() -> Duration>,
}

impl Limit {
    /// `whole`, counted from now.
    pub(crate) fn from_now(whole: Duration) -> Self {
        let started = Instant::now();
        Self { whole, spent: Box::new(move || started.elapsed()) }
    }

    fn is_over(&self) -> bool {
        (self.spent)() >= self.whole
    }
}

/// Adds to `log`, made if it is not there, the line that names what is run as `label`.
pub(crate) fn named(log: &Path, label: &str) -> std::io::Result<()> {
    let mut log = File::options().create(true).append(true).open(log)?;
    log.write_all(format!("$ {label}\n").as_bytes())
}

/// Runs `command`, whose program adds to the log. At its `limit` it is stopped, with everything it started: its process group, and what `stop` stops, which is where something that left that group is
/// found.
pub(crate) fn run(
    mut command: Command,
    limit: &Limit,
    printed: &Printed<'_>,
    stop: &dyn Fn(),
) -> std::io::Result<Outcome> {
    let start = std::fs::metadata(printed.log)?.len();
    let errors = File::create(printed.errors)?;
    command.stdin(Stdio::null()).stdout(errors.try_clone()?).stderr(errors).process_group(0);
    let mut child = command.spawn()?;
    let (status, timed_out) = wait(&mut child, limit, stop)?;
    Ok(Outcome {
        succeeded: !timed_out && status.is_some_and(|s| s.success()),
        timed_out,
        tail: tail(printed.log, start),
    })
}

fn wait(child: &mut Child, limit: &Limit, stop: &dyn Fn()) -> std::io::Result<(Option<ExitStatus>, bool)> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok((Some(status), false));
        }
        if limit.is_over() {
            signal_group(child.id(), Signal::KILL);
            stop();
            child.kill()?;
            // Killed, so it ends.
            // ast-grep-ignore: child-waited-on-without-a-limit
            child.wait()?;
            return Ok((None, true));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The end of what the file gained after `start`, beginning at a line (`ending`).
fn tail(path: &Path, start: u64) -> String {
    let Ok(mut file) = File::open(path) else { return String::new() };
    let end = file.metadata().map_or(start, |m| m.len());
    // One byte more than is shown says whether that begins at a line.
    let most = TAIL as u64 + 1;
    let from = end.saturating_sub(most).max(start);
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(from)).and_then(|_| file.take(most).read_to_end(&mut bytes)).is_err() {
        return String::new();
    }
    ending(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_long_output_begins_at_a_line() {
        let dir = weft_testkit::TempDir::new("buildah-tail");
        let log = dir.path().join("log");
        let before = "an earlier build\n";
        let lines: String = (0..1000).map(|n| format!("line {n:04}\n")).collect();
        std::fs::write(&log, format!("{before}{lines}")).unwrap();
        let end = tail(&log, before.len() as u64);
        assert!(end.starts_with("line ") && end.ends_with("line 0999"), "{end}");
        assert!(end.lines().all(|line| line.len() == "line 0000".len()), "{end}");
        std::fs::write(&log, format!("{before}COPY . .\n")).unwrap();
        assert_eq!(tail(&log, before.len() as u64), "COPY . .");
    }
}
