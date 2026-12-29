//! A build's commands, each run in turn in the project's folder: with the build cache's home, the toolchain, the
//! programs its dependencies installed, and the system its preset names (decision 0158), if any.

use std::path::{Path, PathBuf};

use weft_domain::DeploySpec;
use weft_ports::CommandSpec;

use crate::build_system::System;
use crate::release_command::ReleaseCommand;
use crate::server_build::{BuildRequest, BuildTools};

/// The lines of a failing command's output kept in the report.
const REPORTED_LINES: usize = 20;

/// Which of a build's commands one is. The install puts the dependencies' programs in place and runs with the toolchain's
/// alone, as Vercel's does, so a `pnpm` a dependency installed never stands in for the one the build was given; the
/// others find them first on their `PATH`. The release command alone runs as the app does (`BuildTools::release`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Install,
    Build,
    Release,
}

/// The install, build and release commands, the last only in a first build.
pub(crate) fn of(spec: &DeploySpec, release: ReleaseCommand) -> Vec<(String, Step)> {
    [
        (&spec.build.install_command, Step::Install),
        (&spec.build.build_command, Step::Build),
        (&spec.build.release_command.clone().filter(|_| release.runs()), Step::Release),
    ]
    .into_iter()
    .filter_map(|(command, step)| Some((command.clone()?, step)))
    .collect()
}

/// Runs each command in `dir`, in turn, with the build cache's home and the toolchain's `folders`, the programs the
/// dependencies installed for all but the install, and `system`'s root, variables and programs: why the first that failed
/// failed.
pub(crate) fn run(
    request: &BuildRequest<'_>,
    tools: &BuildTools<'_>,
    commands: &[(String, Step)],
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
    for (command, step) in commands {
        let programs = if *step == Step::Install { &[] } else { &found[..] };
        let runner = if *step == Step::Release { tools.release } else { tools.runner };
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
            services: None,
        };
        let outcome = runner.run(&run).map_err(|error| error.to_string())?;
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
