//! The tests that make real containers, one under `shake --test` and a change's own under `shake --containers`: as root, as
//! the gates run them (`containers.rs`), and held by `shake_containers.sh`, which finds and takes away what is left of the
//! run when it ends, however it ends.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::Duration;

use super::{
    Batch, LOOPS_A_PROCESSOR, Of, RUNS, Test, USAGE, by_a_macro, edited, plural, selection, since, tests_of,
};
use crate::Result;
use crate::containers::{self, AsRoot};
use crate::gates::Mode;
use crate::shake_loops::{self, Loops};

const SCRIPT: &str = "xtask/src/shake_containers.sh";

/// What is said last of a name that only a macro has, as nextest was asked for it in every other crate.
pub(super) const NOT_AMONG_THEM: &str =
    "not among them: a test that a macro makes for weft-adapter-runc or weft-adapter-buildah";

pub(super) const RUN_ONE: &str = "to run one, as root or with sudo: cargo xtask shake --test <name>";

/// For all the runs of a change's own together, after the build: beside the loops, eight of them got five in this (#2207).
const LIMIT: Duration = Duration::from_secs(180);
/// Until when their first run may go on where one of them had not come to its end by then: red if it still has not.
const CEILING: Duration = Duration::from_secs(300);

/// Runs the tests that the change adds or edits beside the loops, each of which is `program`.
pub(super) fn run(root: &Path, program: &Path, args: &[&str]) -> Result {
    let base = match args {
        [] => "origin/main",
        ["--base", base] => base,
        _ => return Err(USAGE.into()),
    };
    let files = since(root, base)?;
    let own = own(root, base, &files)?;
    let others = tests_of(root, &files)?
        .iter()
        .filter(|test| test.0 == containers::CRATE && !own.contains(*test))
        .count();
    let mut last = Vec::new();
    let mode = if std::env::var_os("CI").is_some() { Mode::Ci } else { Mode::Local };
    let ended = shaken(root, program, &Vec::from_iter(own), mode, &mut last);
    last.push(format!(
        "not run: {} of {} in the files it changes, which it does not edit or a macro names\n{RUN_ONE}",
        plural(others, "other test"),
        containers::CRATE
    ));
    print!("{}", edited::with_left(ended, &last.join("\n"))?);
    Ok(())
}

/// Those that the change since `base` adds or edits in `files`, without a macro's, which have no name there.
pub(super) fn own(root: &Path, base: &str, files: &[String]) -> Result<BTreeSet<Test>> {
    let mut own = edited::edited(root, base, files)?;
    own.retain(|(package, name)| package == containers::CRATE && !by_a_macro(name));
    Ok(own)
}

/// Runs `own`, and adds to `last` those that need what this machine has not.
fn shaken(root: &Path, program: &Path, own: &[Test], mode: Mode, last: &mut Vec<String>) -> Result {
    let mut batch = None;
    if !own.is_empty() {
        let held = Held::start(root)?;
        if let Some(listed) = super::tests(root, own, None)? {
            batch = Some(Batch {
                of: Of::Containers,
                held: Some(held),
                ..able(listed, mode, &|can| can(), last)?
            });
        }
    }
    let Some(mut batch) = batch.filter(|batch| !batch.listed.is_empty()) else {
        println!("the change adds or edits no test that makes a container and runs here");
        return Ok(());
    };
    let count = LOOPS_A_PROCESSOR * std::thread::available_parallelism()?.get();
    println!(
        "{}: {RUNS} runs of each, or as many as fit in {} seconds and one at least, beside {count} loops",
        batch.of.count(batch.listed.len()),
        LIMIT.as_secs()
    );
    let loops = Loops::start(count, program, &[shake_loops::COMMAND])?;
    let ended = super::shake(root, &mut batch, RUNS, LIMIT, CEILING)?;
    drop(loops);
    let (said, passed) = ended.judge(&batch.listed);
    println!("\n{said}");
    if passed {
        Ok(())
    } else {
        Err("the tests do not hold on a busy machine, or did not run: see above".into())
    }
}

/// `batch` without the tests that need what this machine has not, each named in `last`; in CI, refused for them.
fn able(
    batch: Batch,
    mode: Mode,
    can: &dyn Fn(containers::Can) -> std::result::Result<(), String>,
    last: &mut Vec<String>,
) -> Result<Batch> {
    if mode == Mode::Ci {
        refuse(batch.listed.iter(), can)?;
    }
    let mut listed = batch.listed.clone();
    for (test, why) in lacking(batch.listed.iter(), can) {
        listed.remove(test);
        last.push(format!("left out: {why}"));
    }
    // By their whole names, as another module may have a test of the same one. In one process they never run, being root's.
    let selected = selection(&Vec::from_iter(listed.iter().cloned()));
    Ok(Batch { selected, listed, programs: Vec::new(), ..batch })
}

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
    let why: Vec<String> = lacking(listed, can).into_iter().map(|(_, why)| why).collect();
    if why.is_empty() { Ok(()) } else { Err(why.join("\n").into()) }
}

/// Those of `listed` that need what this machine has not, once for each such thing, and what is said of it.
fn lacking<'a>(
    listed: impl Iterator<Item = &'a Test>,
    can: &dyn Fn(containers::Can) -> std::result::Result<(), String>,
) -> Vec<(&'a Test, String)> {
    let mut found = Vec::new();
    for test in listed {
        let (package, name) = test;
        for (module, _, needs) in containers::NEEDING_MORE {
            if let (true, Err(missing)) = (name.contains(module), can(needs)) {
                found.push((test, format!("{package} {name} does not run here: {missing}")));
            }
        }
    }
    found
}

#[cfg(test)]
#[cfg(target_os = "linux")]
#[path = "shake_containers_tests.rs"]
mod tests;
