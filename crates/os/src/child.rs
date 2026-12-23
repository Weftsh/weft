//! Waiting for another program, never without a limit. A program that hangs (git on a connection that went quiet, runc
//! on a kernel that will not answer) holds whoever waits for it as long as it likes, and the agent does its work one
//! job at a time: every wait here takes how long it may last, and at that the program is stopped with everything it
//! started. The Rust rule pack's `child-waited-on-without-a-limit` keeps std's own waits, which take none, out of the
//! crates that run programs.

use std::collections::VecDeque;
use std::io::{Error, ErrorKind, Read, Result};
use std::os::fd::AsFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::process::{Pid, kill_process_group};

use crate::output::ending;

pub use rustix::process::Signal;

/// How often a program whose output is read is asked whether it has ended: only one whose output something else still
/// holds is found this way, as the end of its output says it otherwise.
const LOOK: Duration = Duration::from_millis(50);
/// The longest pause between two looks at a program with no output to watch.
const LONGEST_PAUSE: Duration = Duration::from_millis(20);
/// How long a program that was killed is waited for.
const REAPED_WITHIN: Duration = Duration::from_secs(2);
/// The most a pipe holds: what may still be in it when the program that wrote to it has ended.
const PIPE: usize = 1 << 20;

/// Which of its two outputs a program printed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stream {
    Output,
    Errors,
}

/// Runs `command`, in a process group of its own and reading nothing, and answers what it printed once it ends, as
/// `Command::output` does. Not ended within `limit`, it is stopped with everything it started, and the error is of kind
/// `TimedOut` and holds the end of what it had printed to its errors. What the program started and left running is not
/// waited for, whatever it still holds open.
pub fn output_within(command: &mut Command, limit: Duration) -> Result<Output> {
    output_at_most(command, limit, u64::MAX)
}

/// `output_within` of a program that prints as much as whoever wrote what it reads liked: of an output longer than
/// `most` bytes, its last `most` and one more are answered, which says that it was longer, and what came before them is
/// let go of. `most` is no less than `output::TAIL`, or an error could begin inside a line.
pub fn output_at_most(command: &mut Command, limit: Duration, most: u64) -> Result<Output> {
    let (mut stdout, mut stderr) = (VecDeque::new(), VecDeque::new());
    let most = usize::try_from(most).unwrap_or(usize::MAX).saturating_add(1);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let status = watched(command, limit, &mut |from, printed| {
        let held = match from {
            Stream::Output => &mut stdout,
            Stream::Errors => &mut stderr,
        };
        held.extend(printed);
        held.drain(..held.len().saturating_sub(most));
    })?;
    let stderr = Vec::from(stderr);
    let status = status.ok_or_else(|| took_longer(command, limit, &ending(&stderr)))?;
    Ok(Output { status, stdout: stdout.into(), stderr })
}

/// Runs `command` as `output_within` does, handing `printed` what it writes to its output as it comes; its errors go
/// where the caller sent them. Answers how it ended, or `None` when it had not within `limit`, and was stopped.
pub fn printing_within(
    command: &mut Command,
    limit: Duration,
    printed: &mut dyn FnMut(&[u8]),
) -> Result<Option<ExitStatus>> {
    watched(command.stdout(Stdio::piped()), limit, &mut |_, bytes| printed(bytes))
}

/// Runs `command`, in a process group of its own, and answers how it ended, as `Command::status` does; its input and
/// output are what the caller made them. Not ended within `limit`, it is stopped as `output_within` stops it.
pub fn status_within(command: &mut Command, limit: Duration) -> Result<ExitStatus> {
    let mut child = command.process_group(0).spawn()?;
    wait_within(&mut child, limit)?.ok_or_else(|| took_longer(command, limit, ""))
}

/// Waits for `child`, which leads a process group of its own (`process_group(0)`), and answers how it ended; `None`
/// when it had not within `limit`, and was stopped with everything it started.
pub fn wait_within(child: &mut Child, limit: Duration) -> Result<Option<ExitStatus>> {
    let deadline = Instant::now() + limit;
    let mut pause = Duration::from_millis(1);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            stop(child);
            return Ok(None);
        }
        std::thread::sleep(pause.min(left));
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

/// Signals every process of the group `group`; one that is already gone is fine.
pub fn signal_group(group: u32, signal: Signal) {
    // Group 1 is never a program's of ours, and asked for by that number the kernel would signal every process.
    if let Some(group) = i32::try_from(group).ok().filter(|group| *group > 1).and_then(Pid::from_raw) {
        let _ = kill_process_group(group, signal);
    }
}

/// Runs `command` in a process group of its own, handing `sink` what it prints to each output piped here, until it ends;
/// `None` when it had not within `limit`, and was stopped.
fn watched(
    command: &mut Command,
    limit: Duration,
    sink: &mut dyn FnMut(Stream, &[u8]),
) -> Result<Option<ExitStatus>> {
    let deadline = Instant::now() + limit;
    let mut child = command.stdin(Stdio::null()).process_group(0).spawn()?;
    let status = read_to_its_end(&mut child, deadline, sink);
    if !matches!(status, Ok(Some(_))) {
        stop(&mut child);
    }
    status
}

/// Kills `child`'s group and reaps it, which `KILL` leaves next to nothing to wait for; one the kernel will not end
/// yet (stuck on a disk that does not answer) is left to end when it can.
fn stop(child: &mut Child) {
    // It is not reaped yet, so its pid, which names the group, is still its own.
    signal_group(child.id(), Signal::KILL);
    drop(child.kill());
    let killed = Instant::now();
    while matches!(child.try_wait(), Ok(None)) && killed.elapsed() < REAPED_WITHIN {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The error of a program stopped at its limit, which had `said` this by then. That it was stopped is its first line and
/// its last: a pull request's comment shows only the first of a failure, and a list of failures only the last.
fn took_longer(command: &Command, limit: Duration, said: &str) -> Error {
    let program = command.get_program().to_string_lossy().into_owned();
    let limit = if limit.as_secs() == 0 {
        format!("{} ms", limit.as_millis())
    } else {
        format!("{} s", limit.as_secs())
    };
    let stopped = format!("{program} had not ended after {limit}, and was stopped");
    let why =
        if said.is_empty() { stopped } else { format!("{stopped}\n{program} said:\n{said}\n{stopped}") };
    Error::new(ErrorKind::TimedOut, why)
}

/// Hands `sink` everything `child` prints until it ends, and answers how it ended; `None` past `deadline`.
fn read_to_its_end(
    child: &mut Child,
    deadline: Instant,
    sink: &mut dyn FnMut(Stream, &[u8]),
) -> Result<Option<ExitStatus>> {
    let (mut out, mut err) = (child.stdout.take(), child.stderr.take());
    let mut looked = Instant::now();
    // Once it has ended, what it left in its pipes is read, and no more: something it started may print on.
    let mut ended: Option<(ExitStatus, usize)> = None;
    while out.is_some() || err.is_some() {
        let now = Instant::now();
        let left = deadline.saturating_duration_since(now);
        if ended.is_none() && left.is_zero() {
            return Ok(None);
        }
        let length = if ended.is_some() { Duration::ZERO } else { left.min(LOOK) };
        let (out_ready, err_ready) = ready(out.as_ref(), err.as_ref(), length)?;
        let mut read = 0;
        if out_ready {
            read += take(&mut out, Stream::Output, sink)?;
        }
        if err_ready {
            read += take(&mut err, Stream::Errors, sink)?;
        }
        if let Some((status, left)) = &mut ended {
            *left = left.saturating_sub(read);
            if *left == 0 || (!out_ready && !err_ready) {
                return Ok(Some(*status));
            }
        } else if looked.elapsed() >= LOOK {
            looked = Instant::now();
            ended = child.try_wait()?.map(|status| (status, 2 * PIPE));
        }
    }
    match ended {
        Some((status, _)) => Ok(Some(status)),
        None => wait_within(child, deadline.saturating_duration_since(Instant::now())),
    }
}

/// Which of the two has something to read, or has ended, within `length`.
fn ready(out: Option<&impl AsFd>, err: Option<&impl AsFd>, length: Duration) -> Result<(bool, bool)> {
    let mut watched: Vec<PollFd<'_>> = Vec::with_capacity(2);
    watched.extend(out.map(|out| PollFd::new(out, PollFlags::IN)));
    watched.extend(err.map(|err| PollFd::new(err, PollFlags::IN)));
    let length = Timespec::try_from(length).map_err(Error::other)?;
    match poll(&mut watched, Some(&length)) {
        Ok(_) => {}
        Err(rustix::io::Errno::INTR) => return Ok((false, false)),
        Err(error) => return Err(error.into()),
    }
    let mut found = watched.iter().map(|fd| !fd.revents().is_empty());
    let out_ready = out.is_some() && found.next().unwrap_or(false);
    Ok((out_ready, err.is_some() && found.next().unwrap_or(false)))
}

/// Hands `sink` what `pipe` has to read now, and lets go of one that has ended.
fn take(pipe: &mut Option<impl Read>, from: Stream, sink: &mut dyn FnMut(Stream, &[u8])) -> Result<usize> {
    let mut chunk = [0u8; 8192];
    let Some(open) = pipe else { return Ok(0) };
    let read = match open.read(&mut chunk) {
        Ok(read) => read,
        Err(error) if error.kind() == ErrorKind::Interrupted => return Ok(0),
        Err(error) => return Err(error),
    };
    if read == 0 {
        *pipe = None;
    } else {
        sink(from, chunk.get(..read).unwrap_or_default());
    }
    Ok(read)
}

#[cfg(test)]
#[path = "child_tests.rs"]
mod tests;
