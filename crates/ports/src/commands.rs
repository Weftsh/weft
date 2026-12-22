//! Running a build's commands on the server.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// One shell command to run.
#[derive(Clone, Copy)]
pub struct CommandSpec<'a> {
    pub command: &'a str,
    pub dir: &'a Path,
    /// The whole checkout the command builds, which it may change: `dir` is in it. A runner that holds a build
    /// apart (a container) shows it this, and nothing else of the server's data, at the one path every build is
    /// made at there (decision 0156), naming `dir`, `programs` and any path in it a variable names at that path.
    pub checkout: &'a Path,
    pub env: &'a [(String, String)],
    pub timeout: Duration,
    /// A file to add everything the command prints to as it prints it, after a line naming the command
    /// (`$ <command>`): a build's log, which the agent sends on as it grows (decision 0053).
    pub output: Option<&'a Path>,
    /// A shell line to run in place of `command`, which runs it some other way (in a container of its own); the
    /// log and any error still name `command`, the repository's own words.
    pub wrapper: Option<&'a str>,
    /// The folder that is the command's home (`HOME`), kept between a project's builds (decision 0079): a runner
    /// that holds a build apart shows it this too, at the path it has on the server. None: a home of its own, gone
    /// when the command ends.
    pub home: Option<&'a Path>,
    /// An image's filesystem in `checkout`, for a command run against an app built from a Dockerfile (decision
    /// 0083): a runner that holds a build apart runs the command with it as its root, in place of the server's
    /// system, `dir` being the working directory in it, and `env` all the variables it has. One that does not runs
    /// it in `dir` as any other command.
    pub image_root: Option<&'a Path>,
    /// An image's filesystem a runner that holds a build apart shows as the command's whole system, read-only, in
    /// place of the server's (decision 0158): Ruby's, for a Jekyll or Middleman site. The checkout, its home, the
    /// toolchain and the programs are shown as for any build, and `env` carries the image's own variables. One that
    /// does not hold a build apart runs the command on the server's own system.
    pub system_root: Option<&'a Path>,
    /// The folders of the runtime Weft provided for the build (decision 0090), each `bin` first on the command's
    /// `PATH`, in order: a runner that holds a build apart shows them read-only, at the paths they have on the server.
    pub toolchain: &'a [PathBuf],
    /// Folders in `checkout` whose programs come first on the command's `PATH`, before the toolchain's: the
    /// programs its dependencies installed (each `node_modules/.bin` from `dir` up to the checkout's top, nearest
    /// first, as Vercel's builds have them). A runner that holds a build apart finds them in the checkout it shows.
    pub programs: &'a [PathBuf],
    /// Ports on the server's loopback the command may reach: the router's, for a screenshot of a preview through it
    /// (decision 0084). A runner that holds a build apart gives it a network of its own, in which the server's
    /// loopback is out of reach but for these and the proxy the agent's settings name (decision 0166).
    pub reach: &'a [u16],
}

/// The names of its variables alone: their values are secrets.
impl std::fmt::Debug for CommandSpec<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandSpec")
            .field("command", &self.command)
            .field("dir", &self.dir)
            .field("env", &self.env.iter().map(|(name, _)| name).collect::<Vec<_>>())
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

/// Each `node_modules/.bin` from `dir` up to `checkout`, nearest first, as Vercel's builds put them on `PATH`
/// (`getNodeBinPaths`): the programs a project's dependencies installed, in an app's own folder and at the top of the
/// workspace it is in. None for a `dir` outside `checkout`.
pub fn dependency_programs(dir: &Path, checkout: &Path) -> Vec<PathBuf> {
    if !dir.starts_with(checkout) {
        return Vec::new();
    }
    dir.ancestors()
        .take_while(|folder| folder.starts_with(checkout))
        .map(|folder| folder.join("node_modules").join(".bin"))
        .collect()
}

/// How a command ended. `output_tail` is the end of its combined output, for a failure a person can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutcome {
    pub succeeded: bool,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub output_tail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("could not start `{command}`: {reason}")]
pub struct CommandError {
    pub command: String,
    pub reason: String,
}

pub trait CommandRunner {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError>;
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{CommandSpec, dependency_programs};
    use crate::ProcessSpec;
    use weft_domain::AppLimits;

    #[test]
    fn what_is_run_shows_the_names_of_its_variables_alone() {
        let env = vec![("DATABASE_URL".to_owned(), "postgres://let-me-in".to_owned())];
        let command = CommandSpec {
            command: "npm run build",
            dir: Path::new("/b/rev"),
            checkout: Path::new("/b/rev"),
            env: &env,
            timeout: std::time::Duration::from_secs(1),
            output: None,
            wrapper: None,
            home: None,
            image_root: None,
            system_root: None,
            toolchain: &[],
            programs: &[],
            reach: &[],
        };
        let process = ProcessSpec {
            id: "prj_1.rev_1.web".to_owned(),
            command: "npm run build".to_owned(),
            build: PathBuf::from("/b/rev"),
            dir: PathBuf::from("/b/rev"),
            env: env.clone(),
            limits: AppLimits { memory_mb: 1, cpu_millis: 1, pids: 1 },
            image: None,
            toolchain: Vec::new(),
            calls: None,
        };
        for shown in [format!("{command:?}"), format!("{process:?}")] {
            assert!(!shown.contains("let-me-in"), "{shown}");
            assert!(shown.contains("npm run build") && shown.contains("DATABASE_URL"), "{shown}");
        }
    }

    #[test]
    fn finds_each_folder_of_programs_from_the_app_up_to_the_checkouts_top_nearest_first() {
        let found = dependency_programs(Path::new("/b/rev/apps/web"), Path::new("/b/rev"));
        let expected: Vec<PathBuf> = ["/b/rev/apps/web", "/b/rev/apps", "/b/rev"]
            .iter()
            .map(|folder| Path::new(folder).join("node_modules/.bin"))
            .collect();
        assert_eq!(found, expected);
    }

    #[test]
    fn finds_the_checkouts_own_for_an_app_at_its_top_and_none_outside_it() {
        assert_eq!(
            dependency_programs(Path::new("/b/rev"), Path::new("/b/rev")),
            [Path::new("/b/rev/node_modules/.bin")]
        );
        assert!(dependency_programs(Path::new("/b/other"), Path::new("/b/rev")).is_empty());
        assert!(
            dependency_programs(Path::new("/b/revision"), Path::new("/b/rev")).is_empty(),
            "a sibling's name, not a folder in it"
        );
    }
}
