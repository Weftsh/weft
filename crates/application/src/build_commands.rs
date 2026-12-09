//! A build's commands, each run in turn in the project's folder: with the build cache's home, the toolchain, the
//! programs its dependencies installed, and the system its preset names (decision 0158), if any.

use std::path::{Path, PathBuf};

use weft_ports::CommandSpec;

use crate::build_system::System;
use crate::server_build::{BuildRequest, BuildTools};

/// The lines of a failing command's output kept in the report.
const REPORTED_LINES: usize = 20;

/// Runs each command in `dir`, in turn, with the build cache's home and the toolchain's `folders`, the programs the
/// dependencies installed where it says so, and `system`'s root, variables and programs: why the first that failed
/// failed.
pub(crate) fn run(
    request: &BuildRequest<'_>,
    tools: &BuildTools<'_>,
    commands: &[(String, bool)],
    dir: &Path,
    env: &[(String, String)],
    folders: &[PathBuf],
    system: Option<&System>,
) -> Result<(), String> {
    let home = tools.cache.map(|cache| cache.home());
    let env = system.map_or_else(|| env.to_vec(), |system| system.with(env));
    // The dependencies' programs, then what the system's tools installed in the project, as Vercel's `PATH` has them:
    // found by the build and release commands, not the install that puts them there.
    let own = system.map_or_else(Vec::new, |system| system.programs.clone());
    let found: Vec<PathBuf> =
        weft_ports::dependency_programs(dir, request.workdir).into_iter().chain(own).collect();
    for (command, programs) in commands {
        let programs = if *programs { &found[..] } else { &[] };
        let run = CommandSpec {
            command,
            dir,
            checkout: request.workdir,
            env: &env,
            timeout: request.timeout,
            output: request.log,
            wrapper: None,
            home: home.as_deref(),
            image_root: None,
            system_root: system.map(|system| system.root.as_path()),
            toolchain: folders,
            programs,
            reach: &[],
        };
        let outcome = tools.runner.run(&run).map_err(|error| error.to_string())?;
        if !outcome.succeeded {
            let how = if outcome.timed_out {
                format!("ran past its {}s time limit", request.timeout.as_secs())
            } else {
                format!(
                    "exited with {}",
                    outcome.exit_code.map_or_else(|| "a signal".to_owned(), |c| c.to_string())
                )
            };
            return Err(format!("`{command}` {how}{}", tail(&outcome.output_tail)));
        }
    }
    Ok(())
}

fn tail(output: &str) -> String {
    let lines: Vec<&str> = output.lines().collect();
    let kept = lines.get(lines.len().saturating_sub(REPORTED_LINES)..).unwrap_or_default();
    if kept.is_empty() { String::new() } else { format!(":\n{}", kept.join("\n")) }
}
