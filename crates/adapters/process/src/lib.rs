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
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use weft_os::output;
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

/// The agent's `PATH` with `programs` first, then each of `toolchain`'s `bin` folders, in order (decision 0090); none
/// when there are neither, so the agent's own stays as it is.
pub(crate) fn path_with(programs: &[PathBuf], toolchain: &[PathBuf]) -> Option<std::ffi::OsString> {
    if programs.is_empty() && toolchain.is_empty() {
        return None;
    }
    let mut folders: Vec<PathBuf> = programs.to_vec();
    folders.extend(toolchain.iter().map(|folder| folder.join("bin")));
    folders.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
    std::env::join_paths(folders).ok()
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ShellRunner;

impl CommandRunner for ShellRunner {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        if spec.services.is_some() {
            let reason =
                "commands run as plain processes on this server, which have no way to the app's services";
            return Err(CommandError { command: spec.command.to_owned(), reason: reason.to_owned() });
        }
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
            .envs(path_with(spec.programs, spec.toolchain).map(|path| ("PATH", path)))
            // The project's build cache, before the project's own variables, which may name a home of their own.
            .envs(spec.home.map(|home| ("HOME", home.as_os_str())))
            .envs(spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stderr(Stdio::null());
        let failed = |reason: String| CommandError { command: spec.command.to_owned(), reason };
        let mut log = spec
            .output
            .map(|path| open_log(path, spec.command))
            .transpose()
            .map_err(|e| failed(format!("cannot write its log: {e}")))?;
        let mut kept = Vec::new();
        let status = weft_os::printing_within(&mut command, spec.timeout, &mut |printed| {
            // A log that cannot be written to stops being written to; the build and its tail go on.
            if log.as_mut().is_some_and(|file| file.write_all(printed).is_err()) {
                log = None;
            }
            kept.extend_from_slice(printed);
            // One byte more than the end that is kept says whether that begins at a line (`output::ending`).
            let excess = kept.len().saturating_sub(output::TAIL + 1);
            kept.drain(..excess);
        })
        .map_err(|e| failed(e.to_string()))?;
        Ok(CommandOutcome {
            succeeded: status.is_some_and(|s| s.success()),
            exit_code: status.and_then(|s| s.code()),
            timed_out: status.is_none(),
            output_tail: output::ending(&kept),
        })
    }
}

/// Opens a command's log to add to, and names the command in it.
fn open_log(path: &Path, command: &str) -> std::io::Result<File> {
    let mut log = File::options().create(true).append(true).open(path)?;
    log.write_all(format!("$ {command}\n").as_bytes())?;
    Ok(log)
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
