//! Runs a build's commands with `sh -c`, as the repository wrote them, and (`ProcessRuntime`) keeps an app's
//! processes running the same way on laptops and in tests.
//!
//! The commands are the customer's, run on the customer's own server for their own project, with a clean
//! environment (`PASSED_THROUGH`): the agent's token is never theirs to read. On a server, the agent runs each one
//! inside a container of its own (`weft-adapter-runc`'s `BuildContainers`, which hands this runner the line that
//! starts it as a `wrapper`), so a build sees nothing of the server's but its own checkout.

mod group;
mod runtime;
mod usage;

pub use runtime::ProcessRuntime;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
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

/// The agent's `PATH` with each of `toolchain`'s `bin` folders before it, in order (decision 0090); none when there
/// is no toolchain, so the agent's own stays as it is.
pub(crate) fn path_with(toolchain: &[PathBuf]) -> Option<std::ffi::OsString> {
    if toolchain.is_empty() {
        return None;
    }
    let mut folders: Vec<PathBuf> = toolchain.iter().map(|folder| folder.join("bin")).collect();
    folders.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
    std::env::join_paths(folders).ok()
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
        // nosemgrep: shell-script-built-from-values -- a build command is the project's own shell line
        command
            .arg("-c")
            .arg(format!("exec 2>&1\n{}", spec.wrapper.unwrap_or(spec.command)))
            .current_dir(spec.dir)
            // A clean environment: the agent's own (its token among it) is not the build's business.
            .env_clear()
            .envs(passed_through())
            .envs(path_with(spec.toolchain).map(|path| ("PATH", path)))
            // The project's build cache, before the project's own variables, which may name a home of their own.
            .envs(spec.home.map(|home| ("HOME", home.as_os_str())))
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
        let log = spec.output.map(|path| open_log(path, spec.command)).transpose().map_err(|e| {
            let _ = child.kill();
            CommandError { command: spec.command.to_owned(), reason: format!("cannot write its log: {e}") }
        })?;
        let tail = Arc::new(Mutex::new(Vec::new()));
        let reader = child.stdout.take().map(|out| collect(out, Arc::clone(&tail), log));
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
/// Opens a command's log to add to, and names the command in it.
fn open_log(path: &Path, command: &str) -> std::io::Result<File> {
    let mut log = File::options().create(true).append(true).open(path)?;
    log.write_all(format!("$ {command}\n").as_bytes())?;
    Ok(log)
}

/// Reads what a command prints, keeping its end in `tail` and adding all of it to `log` as it comes.
fn collect(
    mut pipe: impl Read + Send + 'static,
    tail: Arc<Mutex<Vec<u8>>>,
    mut log: Option<File>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut chunk = [0u8; 1024];
        while let Ok(read) = pipe.read(&mut chunk) {
            if read == 0 {
                break;
            }
            let chunk = chunk.get(..read).unwrap_or_default();
            // A log that cannot be written to stops being written to; the build and its tail go on.
            if log.as_mut().is_some_and(|file| file.write_all(chunk).is_err()) {
                log = None;
            }
            let mut kept = tail.lock().unwrap_or_else(PoisonError::into_inner);
            kept.extend_from_slice(chunk);
            let excess = kept.len().saturating_sub(TAIL_BYTES);
            kept.drain(..excess);
        }
    })
}

/// What was added to the file at `path` from byte `from` on, in whole lines, and where the next read starts: at
/// most a megabyte a read, so a flood is read over several. A file shorter than `from` was started again, and is
/// read from its start.
pub fn read_whole_lines(path: &Path, from: u64) -> (String, u64) {
    let Ok(mut file) = File::open(path) else { return (String::new(), from) };
    let end = file.metadata().map_or(0, |m| m.len());
    let start = if from > end { 0 } else { from };
    let mut bytes = Vec::new();
    let read =
        file.seek(SeekFrom::Start(start)).and_then(|_| (&mut file).take(1 << 20).read_to_end(&mut bytes));
    if read.is_err() {
        return (String::new(), start);
    }
    let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |last| last + 1);
    let whole = if whole == 0 && bytes.len() == 1 << 20 { bytes.len() } else { whole };
    bytes.truncate(whole);
    (String::from_utf8_lossy(&bytes).into_owned(), start + bytes.len() as u64)
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    fn run(command: &str, timeout: Duration) -> CommandOutcome {
        let dir = TempDir::new("shell");
        let env = [("GREETING".to_owned(), "hello".to_owned())];
        let spec = CommandSpec {
            command,
            dir: dir.path(),
            checkout: dir.path(),
            env: &env,
            timeout,
            output: None,
            wrapper: None,
            home: None,
            image_root: None,
            toolchain: &[],
        };
        ShellRunner.run(&spec).unwrap()
    }

    #[test]
    fn gives_a_build_the_home_it_is_handed() {
        let (dir, home) = (TempDir::new("shell"), TempDir::new("home"));
        let spec = CommandSpec {
            command: "echo \"$HOME\"",
            dir: dir.path(),
            checkout: dir.path(),
            env: &[],
            timeout: Duration::from_secs(5),
            output: None,
            wrapper: None,
            home: Some(home.path()),
            image_root: None,
            toolchain: &[],
        };
        assert_eq!(ShellRunner.run(&spec).unwrap().output_tail, home.path().display().to_string());
    }

    /// A toolchain folder with a `bin/node` that says `says`, as Weft keeps one (decision 0090).
    pub(crate) fn toolchain(says: &str) -> TempDir {
        let folder = TempDir::new("toolchain");
        std::fs::create_dir_all(folder.path().join("bin")).unwrap();
        let node = folder.path().join("bin/node");
        std::fs::write(&node, format!("#!/bin/sh\necho {says}\n")).unwrap();
        std::fs::set_permissions(&node, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        folder
    }

    #[test]
    fn finds_the_toolchains_programs_before_the_servers_own() {
        let (dir, first, second) = (TempDir::new("shell"), toolchain("v22.11.0"), toolchain("v20.18.1"));
        let folders = [first.path().to_path_buf(), second.path().to_path_buf()];
        let spec = CommandSpec {
            command: "node && echo \"$PATH\"",
            dir: dir.path(),
            checkout: dir.path(),
            env: &[],
            timeout: Duration::from_secs(5),
            output: None,
            wrapper: None,
            home: None,
            image_root: None,
            toolchain: &folders,
        };
        let outcome = ShellRunner.run(&spec).unwrap();
        let (said, path) = outcome.output_tail.split_once('\n').unwrap();
        assert_eq!(said, "v22.11.0");
        let expected = format!("{}/bin:{}/bin:", first.path().display(), second.path().display());
        assert!(path.starts_with(&expected), "{path}");
        assert!(path.len() > expected.len(), "the agent's own PATH follows: {path}");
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

    #[test]
    fn adds_what_a_command_prints_to_its_log_as_it_prints_it() {
        let dir = TempDir::new("shell-log");
        let log = dir.path().join("build.log");
        std::fs::write(&log, "$ npm install\nadded 1 package\n").unwrap();
        let command = "echo started; echo warned >&2; while [ ! -f go ]; do sleep 0.05; done; echo done";
        let spec = CommandSpec {
            command,
            dir: dir.path(),
            checkout: dir.path(),
            env: &[],
            timeout: Duration::from_secs(10),
            output: Some(&log),
            wrapper: None,
            home: None,
            image_root: None,
            toolchain: &[],
        };
        std::thread::scope(|scope| {
            let running = scope.spawn(|| ShellRunner.run(&spec).unwrap());
            let deadline = Instant::now() + Duration::from_secs(5);
            while !std::fs::read_to_string(&log).unwrap().contains("warned") {
                assert!(Instant::now() < deadline, "nothing reached the log while the command ran");
                std::thread::sleep(Duration::from_millis(20));
            }
            std::fs::write(dir.path().join("go"), "").unwrap();
            assert!(running.join().unwrap().succeeded);
        });
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            format!("$ npm install\nadded 1 package\n$ {command}\nstarted\nwarned\ndone\n")
        );
    }

    /// A command run inside something else (a container) is still named by the repository's own words, in the
    /// log and in any error, never by the line that starts the container.
    #[test]
    fn runs_a_wrapper_in_its_place_but_names_the_command() {
        let dir = TempDir::new("shell-wrapper");
        let log = dir.path().join("build.log");
        let spec = CommandSpec {
            command: "npm run build",
            dir: dir.path(),
            checkout: dir.path(),
            env: &[],
            timeout: Duration::from_secs(5),
            output: Some(&log),
            wrapper: Some("echo from the wrapper"),
            home: None,
            image_root: None,
            toolchain: &[],
        };
        let outcome = ShellRunner.run(&spec).unwrap();
        assert_eq!(outcome.output_tail, "from the wrapper");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "$ npm run build\nfrom the wrapper\n");
    }

    #[test]
    fn reads_a_log_a_whole_line_at_a_time() {
        let dir = TempDir::new("shell-read");
        let log = dir.path().join("build.log");
        std::fs::write(&log, "one\ntw").unwrap();
        let (read, next) = read_whole_lines(&log, 0);
        assert_eq!((read.as_str(), next), ("one\n", 4));
        std::fs::write(&log, "one\ntwo\n").unwrap();
        assert_eq!(read_whole_lines(&log, next), ("two\n".to_owned(), 8));
        // Started again, shorter: read from its start.
        std::fs::write(&log, "new\n").unwrap();
        assert_eq!(read_whole_lines(&log, 8), ("new\n".to_owned(), 4));
        assert_eq!(read_whole_lines(&dir.path().join("missing.log"), 3), (String::new(), 3));
    }
}
