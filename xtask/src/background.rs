//! A command run beside the gate in the foreground: its output held in a file until it is waited for, and, if the
//! gate in front fails first, stopped with everything it started (its own process group, CLAUDE.md "Known fixes").

use std::fs::File;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use crate::Result;
use crate::temp_folder::TempFolder;

pub(crate) struct Background {
    /// What it is, in messages.
    name: &'static str,
    child: Option<Child>,
    /// Where its log is: gone once it was stopped, as a field is dropped after `drop` has run.
    dir: TempFolder,
    started: Instant,
}

impl Background {
    /// Starts `program args` in `root`, with `env`, writing what it prints to a file of its own.
    pub(crate) fn start(
        root: &Path,
        name: &'static str,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> Result<Self> {
        let slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let dir = TempFolder::made(&slug)?;
        let out = File::create(log(&dir))?;
        let child = Command::new(program)
            .args(args)
            .envs(env.iter().copied())
            .current_dir(root)
            .stdout(out.try_clone()?)
            .stderr(out)
            .process_group(0)
            .spawn()?;
        Ok(Self { name, child: Some(child), dir, started: Instant::now() })
    }

    /// Waits for it to end and says how long it took since it started. What it printed is shown when it failed,
    /// and also when `show`.
    pub(crate) fn finish(mut self, show: bool) -> Result<Duration> {
        let Some(mut child) = self.child.take() else {
            return Err(format!("{} was never started", self.name).into());
        };
        let status = child.wait()?;
        if show || !status.success() {
            print!("{}", std::fs::read_to_string(log(&self.dir)).unwrap_or_default());
        }
        if status.success() {
            Ok(self.started.elapsed())
        } else {
            Err(format!("{} exited with {status}", self.name).into())
        }
    }
}

/// The file in `dir` that holds what it prints.
fn log(dir: &Path) -> PathBuf {
    dir.join("log")
}

impl Drop for Background {
    /// Not waited for: the gate in front failed, and the run stops at the first red gate. Everything it started
    /// goes with it.
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let group = format!("-{}", child.id());
            drop(Command::new("kill").args(["-KILL", "--", &group]).status());
            drop(child.wait());
        }
    }
}

#[test]
fn keeps_its_folder_until_it_is_stopped_and_no_longer() {
    let root = TempFolder::new("background");
    let started = Background::start(&root, "a gate's run", "sleep", &["600"], &[]).unwrap();
    let (dir, id) = (started.dir.to_path_buf(), started.child.as_ref().unwrap().id().to_string());
    let runs = || Command::new("kill").args(["-0", &id]).output().unwrap().status.success();
    assert!(log(&dir).is_file() && runs());
    drop(started);
    assert!(!dir.exists() && !runs());
}
