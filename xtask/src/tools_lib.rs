//! Static checks for the shared helpers under `tools/lib/` and the factory's scripts under `tools/factory/`: `bash -n` on
//! every `*.sh`, and every `*_test.sh` and `*_test.py` must pass (decision 0208). Nothing else ran those smoke tests, so a
//! regression in `prebuilt-bins.sh` could sit green in CI while the helper itself was broken. None may hold what a Mac's
//! bash takes apart, and no `*.py` under `tools/` may use what Python 3.10 brought (decision 1570). No script under
//! `tools/` but one may ask bash for whichever job ends next, and none may take a process for ended because its command
//! line reads empty, or start a program for each process to learn its folder, and one that writes to a repository may not
//! reach its caller's (`tools_lib_git.rs`). A shell test gives whatever it waits for a minute (`tools_lib_waits.rs`), and
//! a Python test gives one a minute for whatever it waits for (`tools_lib_python_waits.rs`).

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use regex_lite::Regex;

use crate::scan::strip_hash_comments;

#[path = "tools_lib_git.rs"]
mod git;

#[path = "tools_lib_python_waits.rs"]
mod python_waits;

#[path = "tools_lib_quotes.rs"]
mod quotes;

#[path = "tools_lib_waits.rs"]
mod waits;

/// Where scripts with tests beside them live.
const DIRS: [&str; 2] = ["tools/lib", "tools/factory"];

/// The one script that may use `wait -n`: its test holds what it does when bash names no job.
const WAITS_FOR_ANY: &str = "tools/factory/stack.sh";

/// Tests of scripts that only ever run on Linux, by the script's name, and why a Mac cannot run them.
const LINUX_ONLY: &[(&str, &str)] = &[
    (
        "e2e-server_test.py",
        "server.sh finds a server's programs in /proc, and gives it addresses in 127.0.0.0/8",
    ),
    (
        "e2e-systemctl_test.py",
        "tools/e2e/systemctl starts a unit with setsid and getent, as only Linux has them",
    ),
    ("stack_test.py", "stack.sh starts the real programs, which take /proc, apt and root's containers"),
    ("warm_test.sh", "warm.sh sets up a Linux cloud session, with GNU's stat, sha256sum and timeout"),
];

/// Every variable a test of a script gets, node's too: the caller's own where there is no value here, if it is set there.
/// One that needs another sets it itself, or it is added here with the reason. Whatever else a shell, a commit hook or an
/// agent has set stays out, as it made tests fail, or write to the commit being made, for a reason CI never saw.
const VARIABLES: [(&str, Option<&str>); 4] =
    [("PATH", None), ("HOME", None), ("TMPDIR", None), ("LC_ALL", Some("C"))];

/// When a script test is worth a line: it took `slow` or more, or it still runs after another `every`.
struct Pace {
    slow: Duration,
    every: Duration,
}

/// A run that its time limit stops shows in its last lines what it waited for (issue 1112).
const PACE: Pace = Pace { slow: Duration::from_secs(10), every: Duration::from_secs(60) };

/// Whether `test` is left out here because this is a Mac, which it says on a line of its own. Never on Linux.
pub(crate) fn left_out_on_a_mac(test: &str, why: &str) -> bool {
    if cfg!(target_os = "macos") {
        eprintln!("  not run on a Mac: {test}: {why}");
    }
    cfg!(target_os = "macos")
}

/// What is wrong with the scripts in `DIRS`: syntax errors, or a failing test. And what `refused_lines` finds under
/// `tools/`, and what Python under `tools/` uses that 3.9 lacks (`tools_python`),
/// and its tests' short waits (`python_waits`).
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let mut problems = bash_syntax(root);
    problems.extend(refused_lines(root, &root.join("tools")));
    problems.extend(crate::tools_python::shape(root));
    problems.extend(python_waits::shape(root));
    problems.extend(run_tests(root, &PACE, &|line| println!("  {line}")));
    problems
}

/// A test of whether a process's command line or environment is empty, which both are for a moment in every `exec`. What
/// comes after a `;`, `|` or `&` is no longer that test, but a command that may read them.
const EMPTY_IN_AN_EXEC: &str =
    r#"(?:\[|\btest)\s+(?:!\s+)?-[nz]\s+"?\$\([^;|&]*/proc/[^;|&]*/(?:cmdline|environ)\b"#;

/// A `readlink` of `cwd` in a folder that a variable names, as a loop over the machine's processes asks for each.
const FOLDER_OF_EACH: &str = r"\breadlink\s[^;|&)]*\$\{?[A-Za-z_][^\s;|&)]*/cwd\b";

/// Each `wait -n` in a `*.sh` in `dir` or below it, but for the script that may, each `EMPTY_IN_AN_EXEC`, each
/// `FOLDER_OF_EACH`, and what `git::refused` and `waits::refused` find.
fn refused_lines(root: &Path, dir: &Path) -> Vec<String> {
    let Ok(empty) = Regex::new(EMPTY_IN_AN_EXEC) else {
        return vec!["EMPTY_IN_AN_EXEC is no pattern".to_owned()];
    };
    let Ok(folder) = Regex::new(FOLDER_OF_EACH) else {
        return vec!["FOLDER_OF_EACH is no pattern".to_owned()];
    };
    let mut entries: Vec<_> = match std::fs::read_dir(dir) {
        Ok(entries) => entries.flatten().collect(),
        Err(error) => return vec![format!("{} cannot be read: {error}", dir.display())],
    };
    entries.sort_by_key(std::fs::DirEntry::path);
    let mut problems = Vec::new();
    for entry in entries {
        let path = entry.path();
        // Not `is_dir`, which follows a link, and so could go round for ever.
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            problems.extend(refused_lines(root, &path));
            continue;
        }
        let rel = path.strip_prefix(root).unwrap_or(&path).display().to_string();
        if !rel.ends_with(".sh") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let script = quotes::read(&text);
        problems.extend(git::refused(&rel, &script));
        problems.extend(waits::refused(&rel, &script));
        for (number, line) in script.bare.lines().enumerate() {
            if line.contains("/proc/") && empty.is_match(line) {
                problems.push(format!(
                    "{rel}:{}: a process that runs has an empty command line and environment for a moment in every \
                     `exec`: it has ended when `/proc/<pid>` is gone, or its state in `/proc/<pid>/stat` is `Z`",
                    number + 1
                ));
            }
            if line.contains("readlink") && folder.is_match(line) {
                problems.push(format!(
                    "{rel}:{}: a `readlink` for each process takes seconds on a busy machine (issue 1406): \
                     `weft_e2e_folders <pid>...` of tools/lib/e2e-stop.sh says the folders of them all at once",
                    number + 1
                ));
            }
        }
        for (number, line) in script.code.lines().enumerate() {
            if rel != WAITS_FOR_ANY && is_wait_n(line) {
                problems.push(format!(
                    "{rel}:{}: `wait -n` can come back without a job though one has ended (bash 5.2): wait for each by \
                     its pid, `wait \"$pid\"`",
                    number + 1
                ));
            }
        }
    }
    problems
}

/// Whether a command on `line`, a line of a script's code, is `wait` with the option `n`, alone or among others (`-fn`,
/// `-p pid -n`).
fn is_wait_n(line: &str) -> bool {
    line.contains("wait")
        && line.split([';', '&', '|', '(', ')', '`']).any(|part| {
            let mut words = part.split_whitespace().skip_while(|word| *word != "wait").skip(1);
            words.any(|word| word.strip_prefix('-').is_some_and(|options| options.contains('n')))
        })
}

/// `"$(f "{a,b}")"` as bash 3.2, a Mac's, sees it: to it the inner quotes end the outer ones, so the braces stand bare and
/// `f` is run once for `a` and once for `b`. Not in `v="$(...)"`, whose value no bash takes apart, nor `${a:-b,c}`.
const TAKEN_APART: &str = r#"(?:^|[^=])"\$\((?:[^"\\]|\\.)*"(?:(?:[^"\\]|\\.)*(?:[^"\\$]|\\.))?\{(?:[^"\\}]|\\.)*(?:,|\.\.)(?:[^"\\]|\\.)*\}"#;

/// Each line of a script that bash 3.2 takes apart at its braces, though the bash of every Linux does not.
fn taken_apart(rel: &str, text: &str) -> Vec<String> {
    let Ok(pattern) = Regex::new(TAKEN_APART) else { return vec!["TAKEN_APART is no pattern".to_owned()] };
    let text = strip_hash_comments(text);
    let lines = text.lines().enumerate().filter(|(_, line)| pattern.is_match(line));
    lines
        .map(|(number, _)| {
            format!(
                "{rel}:{}: bash 3.2, a Mac's, takes `\"$(f \"{{a,b}}\")\"` apart at the comma: put what is in the braces \
                 in a variable first, and pass that",
                number + 1
            )
        })
        .collect()
}

fn list_scripts(root: &Path, extensions: &[&str]) -> Result<Vec<PathBuf>, String> {
    let mut scripts = Vec::new();
    for dir in DIRS {
        let entries =
            std::fs::read_dir(root.join(dir)).map_err(|error| format!("{dir} cannot be read: {error}"))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| extensions.contains(&ext)) {
                scripts.push(path);
            }
        }
    }
    scripts.sort();
    Ok(scripts)
}

fn bash_syntax(root: &Path) -> Vec<String> {
    let scripts = match list_scripts(root, &["sh"]) {
        Ok(scripts) => scripts,
        Err(error) => return vec![error],
    };
    let mut problems = Vec::new();
    for script in scripts {
        let rel = script.strip_prefix(root).unwrap_or(&script).display();
        if let Ok(text) = std::fs::read_to_string(&script) {
            problems.extend(taken_apart(&rel.to_string(), &text));
        }
        match output(Command::new("bash").arg("-n").arg(&script)) {
            Ok(output) if output.status.success() => {}
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                problems.push(format!("{rel}: bash -n failed: {stderr}"));
            }
            Err(error) => problems.push(format!("{rel}: could not run bash -n: {error}")),
        }
    }
    problems
}

/// Side by side: each has a folder of its own, and most of them wait more than they work. `say` gets the lines of `pace`.
fn run_tests(root: &Path, pace: &Pace, say: &dyn Fn(&str)) -> Vec<String> {
    let scripts = match list_scripts(root, &["sh", "py"]) {
        Ok(scripts) => scripts,
        Err(error) => return vec![error],
    };
    let is_a_test =
        |script: &&PathBuf| script.strip_prefix(root).is_ok_and(|rel| takes(&rel.to_string_lossy()));
    let scripts: Vec<&PathBuf> = scripts.iter().filter(is_a_test).collect();
    std::thread::scope(|scope| {
        let (ended, ends) = mpsc::channel();
        let running: Vec<_> = scripts
            .iter()
            .map(|script| {
                let ended = ended.clone();
                let test = scope.spawn(move || {
                    let found = run_test(root, script);
                    // Whoever listens does so until the last test ended.
                    let _ = ended.send(*script);
                    found
                });
                (script, test)
            })
            .collect();
        drop(ended);
        tell(root, pace, say, scripts.clone(), &ends);
        running
            .into_iter()
            .filter_map(|(script, test)| {
                test.join().unwrap_or_else(|_| Some(format!("{}: its run broke off", script.display())))
            })
            .collect()
    })
}

/// Says which of the tests `running` took long, as each of them `ends`, and now and then which have not ended.
fn tell(
    root: &Path,
    pace: &Pace,
    say: &dyn Fn(&str),
    mut running: Vec<&PathBuf>,
    ends: &mpsc::Receiver<&PathBuf>,
) {
    let name = |script: &Path| script.strip_prefix(root).unwrap_or(script).display().to_string();
    let started = Instant::now();
    let mut next = pace.every;
    loop {
        match ends.recv_timeout(next.saturating_sub(started.elapsed())) {
            Ok(script) => {
                running.retain(|other| *other != script);
                let took = started.elapsed();
                if took >= pace.slow {
                    say(&format!("{} took {:.0} s", name(script), took.as_secs_f64()));
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let names: Vec<_> = running.iter().map(|script| name(script)).collect();
                say(&format!("after {:.0} s still running: {}", next.as_secs_f64(), names.join(", ")));
                next += pace.every;
            }
            // Every test has ended, also one whose run broke off.
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Whether `file`, from the repository's root, is a script test that `run_tests` runs. `test_files.rs` asks it too.
pub(crate) fn takes(file: &str) -> bool {
    let path = Path::new(file);
    DIRS.iter().any(|dir| path.parent() == Some(Path::new(dir))) && runs_with(path).is_some()
}

/// What runs `script`, and its options, when it is a test.
fn runs_with(script: &Path) -> Option<(&'static str, &'static [&'static str])> {
    let name = script.file_name()?.to_str()?;
    if name.ends_with("_test.sh") {
        Some(("bash", &[]))
    } else if name.ends_with("_test.py") {
        // `-B`: no `__pycache__` beside the scripts, which other checks would read.
        Some(("python3", &["-B"]))
    } else {
        None
    }
}

/// What starts the test `rel` from the top of the repository at `root`, and the same to type by hand; nothing when it is
/// no test. `shake_scripts.rs` starts one with it too.
pub(crate) fn command(root: &Path, rel: &str) -> Option<(Command, String)> {
    let (program, options) = runs_with(Path::new(rel))?;
    let mut test = Command::new(program);
    test.args(options).arg(rel).current_dir(root);
    let by_hand = only_what_is_named(&mut test);
    let words = [&[program], options, &[rel]].concat().join(" ");
    Some((test, format!("{by_hand} {words}")))
}

/// Leaves `test` the `VARIABLES` and no other; what does the same by hand, ahead of its words. `test_files.rs` starts
/// node's tests with it.
pub(crate) fn only_what_is_named(test: &mut Command) -> String {
    test.env_clear();
    let mut by_hand = "env -i".to_owned();
    for (name, value) in VARIABLES {
        if let Some(value) = value {
            test.env(name, value);
            by_hand.push_str(&format!(" {name}={value}"));
        } else if let Some(value) = std::env::var_os(name) {
            test.env(name, value);
            by_hand.push_str(&format!(" {name}=\"${name}\""));
        }
    }
    by_hand
}

/// Starts `program`, never while another thread here starts one; once started, they run side by side.
///
/// std forks a program that is named without its folder and gets a `PATH` of its own, and reads a pipe until the new
/// program closes it. A Mac cannot make a pipe that is closed on exec from the start, so std marks it right after. One
/// forked in between keeps the pipe open, and the first one's start waits until that other one ends (issue 1995).
pub(crate) fn start(program: &mut Command) -> std::io::Result<Child> {
    static STARTING: Mutex<()> = Mutex::new(());
    let _alone = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    // ast-grep-ignore: script-started-beside-another -- the one place that starts them, one at a time.
    program.spawn()
}

/// What `program` printed and how it ended, started as [`start`] does.
fn output(program: &mut Command) -> std::io::Result<Output> {
    start(program.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))?.wait_with_output()
}

/// What is wrong when `script` is a test that does not pass.
fn run_test(root: &Path, script: &Path) -> Option<String> {
    let name = script.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let rel = script.strip_prefix(root).unwrap_or(script).display().to_string();
    let (mut test, by_hand) = command(root, &rel)?;
    if let Some((_, why)) = LINUX_ONLY.iter().find(|(test, _)| *test == name)
        && left_out_on_a_mac(&rel, why)
    {
        return None;
    }
    let output = match output(&mut test) {
        Ok(output) if output.status.success() => return None,
        Ok(output) => output,
        Err(error) => return Some(format!("{rel}: could not run: {error}")),
    };
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let mut detail = format!("{rel}: exited with {}", output.status);
    if !stdout.is_empty() {
        detail.push_str("\n    stdout: ");
        detail.push_str(&stdout);
    }
    if !stderr.is_empty() {
        detail.push_str("\n    stderr: ");
        detail.push_str(&stderr);
    }
    Some(format!("{detail}\n    the same by hand, from the top of the repository:\n    {by_hand}"))
}

#[cfg(test)]
#[path = "tools_lib_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "tools_lib_limits_tests.rs"]
mod limits;
