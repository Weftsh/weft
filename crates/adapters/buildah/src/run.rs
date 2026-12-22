//! Runs buildah with a time limit, everything it prints added to the build's log in the order it was printed.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// How much of the end of what buildah printed a failure carries.
const TAIL_BYTES: u64 = 4096;

pub(crate) struct Outcome {
    pub(crate) succeeded: bool,
    pub(crate) timed_out: bool,
    /// The end of what it printed.
    pub(crate) tail: String,
}

/// Runs `command`, its output and errors both added to `output` (or to a file of its own, removed afterwards)
/// after a line naming it as `label`. At `timeout` it is stopped, with everything it started: its process group, and
/// what `stop` stops, which is where something that left that group is found.
pub(crate) fn run(
    mut command: Command,
    label: &str,
    timeout: Duration,
    output: Option<&Path>,
    stop: &dyn Fn(),
) -> std::io::Result<Outcome> {
    let scratch = output
        .is_none()
        .then(|| std::env::temp_dir().join(format!("weft-buildah-{}-{}.log", std::process::id(), nanos())));
    let path: PathBuf = output.map_or_else(|| scratch.clone().unwrap_or_default(), Path::to_path_buf);
    let mut log = File::options().create(true).append(true).open(&path)?;
    log.write_all(format!("$ {label}\n").as_bytes())?;
    let start = log.metadata()?.len();
    command.stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log.try_clone()?).process_group(0);
    let outcome = command.spawn().and_then(|mut child| {
        let (status, timed_out) = wait(&mut child, timeout, stop)?;
        Ok(Outcome {
            succeeded: !timed_out && status.is_some_and(|s| s.success()),
            timed_out,
            tail: tail(&path, start),
        })
    });
    if let Some(scratch) = scratch {
        let _ = std::fs::remove_file(scratch);
    }
    outcome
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
        std::thread::sleep(Duration::from_millis(50));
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

/// A number that differs between two calls, for a scratch name.
pub(crate) fn nanos() -> u128 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}
