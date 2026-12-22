//! Runs buildah with a time limit, everything it prints added to the build's log in the order it was printed.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// How much of the end of what buildah printed a failure carries.
const TAIL_BYTES: u64 = 4096;

pub(crate) struct Outcome {
    pub(crate) succeeded: bool,
    pub(crate) timed_out: bool,
    /// Where in the log what it printed starts.
    pub(crate) start: u64,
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

/// Runs `command`, whose program adds to the log, after a line naming it as `label`. At `timeout` it is stopped, with
/// everything it started: its process group, and what `stop` stops, which is where something that left that group is
/// found.
pub(crate) fn run(
    mut command: Command,
    label: &str,
    timeout: Duration,
    printed: &Printed<'_>,
    stop: &dyn Fn(),
) -> std::io::Result<Outcome> {
    let mut log = File::options().create(true).append(true).open(printed.log)?;
    log.write_all(format!("$ {label}\n").as_bytes())?;
    let start = log.metadata()?.len();
    let errors = File::create(printed.errors)?;
    command.stdin(Stdio::null()).stdout(errors.try_clone()?).stderr(errors).process_group(0);
    let mut child = command.spawn()?;
    let (status, timed_out) = wait(&mut child, timeout, stop)?;
    Ok(Outcome {
        succeeded: !timed_out && status.is_some_and(|s| s.success()),
        timed_out,
        start,
        tail: tail(printed.log, start),
    })
}

/// Adds a line of Weft's own to `log`.
pub(crate) fn say(log: &Path, line: &str) {
    let _ = File::options().append(true).open(log).and_then(|mut log| writeln!(log, "{line}"));
}

fn wait(
    child: &mut Child,
    timeout: Duration,
    stop: &dyn Fn(),
) -> std::io::Result<(Option<ExitStatus>, bool)> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok((Some(status), false));
        }
        if started.elapsed() >= timeout {
            // `kill -KILL -<pgid>` stops buildah and every process it started, with no `unsafe` code.
            let group = format!("-{}", child.id());
            let killed = Command::new("kill").args(["-KILL", "--", &group]).status();
            stop();
            if !killed.is_ok_and(|status| status.success()) {
                child.kill()?;
            }
            child.wait()?;
            return Ok((None, true));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The last `TAIL_BYTES` the file gained after `start`.
fn tail(path: &Path, start: u64) -> String {
    let Ok(mut file) = File::open(path) else { return String::new() };
    let end = file.metadata().map_or(start, |m| m.len());
    let from = end.saturating_sub(TAIL_BYTES).max(start);
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(from)).and_then(|_| file.read_to_end(&mut bytes)).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&bytes).trim().to_owned()
}
