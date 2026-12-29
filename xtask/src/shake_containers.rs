//! The tests that make real containers under `shake --test`: as root, as the gates run them (`containers.rs`), and held by
//! `shake_containers.sh`, which finds and takes away what is left of the run when it ends, however it ends.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};

use super::{Batch, Test};
use crate::Result;
use crate::containers::{self, AsRoot};

const SCRIPT: &str = "xtask/src/shake_containers.sh";

/// What is said last of a name that only a macro has, as nextest was asked for it in every other crate.
pub(super) const NOT_AMONG_THEM: &str =
    "not among them: a test that a macro makes for weft-adapter-runc or weft-adapter-buildah";

/// A run of these tests, from before their build until nothing of it is left.
pub(super) struct Held {
    script: Child,
    said: BufReader<ChildStdout>,
    /// The variable cargo reads a runner from, and the one that starts a test in this run.
    pub(super) runner: (String, String),
}

impl Held {
    /// Before the build, so that a machine that cannot run them says so at once.
    pub(super) fn start(root: &Path) -> Result<Self> {
        let as_root = containers::as_root()
            .map_err(|why| format!("the tests of {} do not run here: {why}", containers::CRATE))?;
        Self::under(root, &as_root)
    }

    fn under(root: &Path, as_root: &AsRoot) -> Result<Self> {
        let sudo = match as_root {
            AsRoot::Already => "",
            AsRoot::Under(sudo) => sudo,
        };
        let mut words = sudo.split_whitespace().chain(["bash"]);
        let mut script = Command::new(words.next().unwrap_or_default())
            .args(words)
            .arg(root.join(SCRIPT))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let said = BufReader::new(script.stdout.take().ok_or("the script has no stdout")?);
        let mut held = Self { script, said, runner: (containers::runner_variable()?, String::new()) };
        let program = held.line()?;
        held.runner.1 = format!("{sudo} sh {program}").trim().to_owned();
        Ok(held)
    }

    fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        self.said.read_line(&mut line)?;
        let line = line.trim();
        if line.is_empty() {
            return Err(format!("{SCRIPT} ended: what it said is above").into());
        }
        Ok(line.to_owned())
    }

    /// Before the tests are stopped: what each that runs now has made is known by its process.
    pub(super) fn note(&mut self) -> Result {
        self.script.stdin.as_mut().ok_or("the run is over")?.write_all(b"note\n")?;
        self.line().map(drop)
    }

    /// Ends whatever is left of the run, and takes away what it made.
    pub(super) fn end(&mut self) -> Result {
        drop(self.script.stdin.take());
        let status = self.script.wait()?;
        if status.success() { Ok(()) } else { Err(format!("{SCRIPT} ended with {status}").into()) }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        drop(self.end());
    }
}

/// `batch`, run as root in `held`; refused where one of its tests needs what this machine has not.
pub(super) fn batch(batch: Batch, held: Held) -> Result<Batch> {
    refuse(batch.listed.iter(), &|can| can())?;
    Ok(Batch { held: Some(held), ..batch })
}

fn refuse<'a>(
    listed: impl Iterator<Item = &'a Test>,
    can: &dyn Fn(containers::Can) -> std::result::Result<(), String>,
) -> Result {
    let mut why = Vec::new();
    for (package, name) in listed {
        for (module, _, needs) in containers::NEEDING_MORE {
            if let (true, Err(missing)) = (name.contains(module), can(needs)) {
                why.push(format!("{package} {name} does not run here: {missing}"));
            }
        }
    }
    if why.is_empty() { Ok(()) } else { Err(why.join("\n").into()) }
}

#[cfg(test)]
#[cfg(target_os = "linux")]
#[path = "shake_containers_tests.rs"]
mod tests;
