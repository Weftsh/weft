//! Runs a build's commands with `sh -c`, as the repository wrote them, and (`ProcessRuntime`) keeps an app's
//! processes running the same way on laptops and in tests.
//!
//! The commands are the customer's, run on the customer's own server for their own project. Isolation (a
//! rootless BuildKit sandbox) comes with the builder; this runs them as the agent's unprivileged user, with a
//! clean environment (`PASSED_THROUGH`): the agent's token is never theirs to read.

mod runtime;

pub use runtime::ProcessRuntime;

use std::io::Read;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use weft_ports::{CommandError, CommandOutcome, CommandRunner, CommandSpec};

/// What a build or an app gets of the agent's environment: where its tools and home are, and how this server
/// reaches the internet (a proxy, extra CA certificates), which `npm install` behind a company proxy needs.
/// Nothing else, so the agent's token never reaches a command a repository or one of its dependencies wrote.
pub(crate) const PASSED_THROUGH: [&str; 13] = [
    "PATH",
    "HOME",
    "LANG",
    "TMPDIR",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
];

/// The agent's own values of `PASSED_THROUGH`, for a command it starts.
pub(crate) fn passed_through() -> impl Iterator<Item = (&'static str, std::ffi::OsString)> {
    PASSED_THROUGH.into_iter().filter_map(|key| Some((key, std::env::var_os(key)?)))
}

/// How much of the end of a command's output is kept for the report.
pub(crate) const TAIL_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, Default)]
pub struct ShellRunner;

impl CommandRunner for ShellRunner {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        let mut command = Command::new("sh");
        // `exec 2>&1` sends errors down the same pipe as output, so the log keeps the order it was written in
        // (two pipes read by two threads would interleave by chance).
        command
            .arg("-c")
            .arg(format!("exec 2>&1\n{}", spec.command))
            .current_dir(spec.dir)
            // A clean environment: the agent's own (its token among it) is not the build's business.
            .env_clear()
            .envs(passed_through())
            .envs(spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Its own process group, so a time limit stops everything the command started, not just the shell.
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command
            .spawn()
            .map_err(|e| CommandError { command: spec.command.to_owned(), reason: e.to_string() })?;
        let tail = Arc::new(Mutex::new(Vec::new()));
        let reader = child.stdout.take().map(|out| collect(out, Arc::clone(&tail)));
        let (status, timed_out) = wait(&mut child, spec.timeout)
            .map_err(|e| CommandError { command: spec.command.to_owned(), reason: e.to_string() })?;
        if let Some(reader) = reader {
            let _ = reader.join();
        }
        let output = tail.lock().unwrap_or_else(PoisonError::into_inner).clone();
        Ok(CommandOutcome {
            succeeded: !timed_out && status.is_some_and(|s| s.success()),
            exit_code: status.and_then(|s| s.code()),
            timed_out,
            output_tail: String::from_utf8_lossy(&output).trim().to_owned(),
        })
    }
}

/// Waits for the child, killing it at the time limit. Returns its status (none if killed) and whether it timed out.
fn wait(child: &mut Child, timeout: Duration) -> std::io::Result<(Option<std::process::ExitStatus>, bool)> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok((Some(status), false));
        }
        if started.elapsed() >= timeout {
            kill_group(child)?;
            child.wait()?;
            return Ok((None, true));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Stops the command and everything it started. `kill -KILL -<pgid>` signals the whole process group without
/// `unsafe` code; the shell's own kill is the fallback.
fn kill_group(child: &mut Child) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let group = format!("-{}", child.id());
        let killed = Command::new("kill").args(["-KILL", "--", &group]).status();
        if killed.is_ok_and(|status| status.success()) {
            return Ok(());
        }
    }
    child.kill()
}

/// Reads the pipe to its end, keeping the last `TAIL_BYTES`.
fn collect(mut pipe: impl Read + Send + 'static, tail: Arc<Mutex<Vec<u8>>>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut chunk = [0u8; 1024];
        while let Ok(read) = pipe.read(&mut chunk) {
            if read == 0 {
                break;
            }
            let mut kept = tail.lock().unwrap_or_else(PoisonError::into_inner);
            kept.extend_from_slice(chunk.get(..read).unwrap_or_default());
            let excess = kept.len().saturating_sub(TAIL_BYTES);
            kept.drain(..excess);
        }
    })
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    fn run(command: &str, timeout: Duration) -> CommandOutcome {
        let dir = TempDir::new("shell");
        let env = [("GREETING".to_owned(), "hello".to_owned())];
        ShellRunner.run(&CommandSpec { command, dir: dir.path(), env: &env, timeout }).unwrap()
    }

    #[test]
    fn runs_a_command_in_its_directory_with_its_environment() {
        let outcome = run("echo $GREETING > out.txt && cat out.txt", Duration::from_secs(5));
        assert!(outcome.succeeded);
        assert_eq!((outcome.exit_code, outcome.output_tail.as_str()), (Some(0), "hello"));
    }

    /// A build runs the repository's commands and every dependency's install scripts: the agent's own
    /// environment, its token among it, must not reach them. Every name a build sees is one it was given, one
    /// passed through on purpose, or one `sh` sets itself.
    #[test]
    fn gives_a_build_none_of_the_agents_own_environment() {
        let outcome = run("env", Duration::from_secs(5));
        let names: Vec<&str> =
            outcome.output_tail.lines().filter_map(|line| line.split('=').next()).collect();
        let allowed = |name: &str| {
            PASSED_THROUGH.contains(&name) || ["GREETING", "PWD", "SHLVL", "_", "OLDPWD"].contains(&name)
        };
        let leaked: Vec<&&str> = names.iter().filter(|name| !allowed(name)).collect();
        assert!(leaked.is_empty(), "the build saw {leaked:?}");
        assert!(names.contains(&"PATH") && names.contains(&"GREETING"), "{names:?}");
    }

    #[test]
    fn reports_a_failing_command_with_the_end_of_its_output() {
        let outcome =
            run("echo building; echo 'error: missing script build' >&2; exit 3", Duration::from_secs(5));
        assert!(!outcome.succeeded && !outcome.timed_out);
        assert_eq!(outcome.exit_code, Some(3));
        assert!(outcome.output_tail.ends_with("error: missing script build"), "{}", outcome.output_tail);
    }

    #[test]
    fn keeps_output_and_errors_in_the_order_they_were_written() {
        for _ in 0..20 {
            let outcome = run("echo one; echo two >&2; echo three", Duration::from_secs(5));
            assert_eq!(outcome.output_tail, "one\ntwo\nthree");
        }
    }

    #[test]
    fn stops_a_command_and_everything_it_started_at_its_time_limit() {
        let started = Instant::now();
        let outcome = run("sleep 5; echo never", Duration::from_millis(200));
        assert!(outcome.timed_out && !outcome.succeeded);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn keeps_only_the_end_of_a_long_output() {
        let outcome = run("seq 1 20000", Duration::from_secs(5));
        assert!(outcome.output_tail.len() <= TAIL_BYTES);
        assert!(outcome.output_tail.ends_with("20000"));
    }
}
