//! The dashboard's gate (decision 0042): install from the lockfile; `web/sdk`'s and `web/ui`'s tests and types; the
//! dashboard's static build and types; then its features (specs/features/dashboard) in a real browser against the
//! real control plane, in three shards side by side (`web/dashboard/tests/shards.mjs`), each with its own control
//! planes and stand-ins, on each of the runners CI splits them across. The control plane builds beside the Node steps, unless the tests have just built it, and the
//! type checks (each `tsc` on one processor) beside the build, the dashboard's once its build has ended. Needs pnpm
//! (corepack gives the pinned one) and a Chrome (`CHROME_PATH`, as the site's gate finds it).

use std::path::Path;
use std::time::SystemTime;

use crate::Result;
use crate::background::Background;
use crate::gates::{Mode, has_tool, missing};
use crate::legs::Part;
use crate::metadata::cargo;
use crate::site::{chrome, pnpm};
use crate::web_suites::Suite;

/// Where the browser features find the control plane (`web/dashboard/playwright.config.ts`).
const CONTROL_PLANE: &str = "target/debug/weft-control-plane";

/// The Chrome the browser features run in, or the tool this machine lacks for them and where it comes from.
pub(crate) fn tools() -> std::result::Result<String, &'static str> {
    if !has_tool("pnpm", &["--version"]) {
        return Err("pnpm (Node 22 and `corepack enable`)");
    }
    chrome().ok_or("Chrome (set CHROME_PATH)")
}

/// What the builds and the browser features are told.
pub(crate) const fn env<'a>(chrome: &'a str, part: &'a str) -> [(&'static str, &'a str); 4] {
    [
        ("CHROME_PATH", chrome),
        // Next.js would otherwise phone home on every build.
        ("NEXT_TELEMETRY_DISABLED", "1"),
        ("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0"),
        // Which of the browser features this runner has, where CI splits them across runners (`shards.mjs`).
        ("WEFT_TEST_PART", part),
    ]
}

/// Builds what the browser features need, and nothing else.
pub(crate) fn build(root: &Path, env: &[(&str, &str)]) -> Result {
    let control_plane = begin(root, env, SystemTime::now())?;
    pages(root, env)?;
    end(control_plane)
}

/// Starts the control plane's build, unless one written since `tests_started` is there, and installs the web packages.
fn begin(root: &Path, env: &[(&str, &str)], tests_started: SystemTime) -> Result<Option<Background>> {
    // The tests' build makes the control plane's program for its own tests (`bins/control-plane/tests`) whenever the
    // control plane is among the crates tested, so one written since they started is this tree's. Built again with
    // its crate's features alone (those of the crates tested beside it differ, as tokio's do), every Weft crate would
    // be compiled once more: 90 to 108 s of a run on CI's runner.
    let control_plane = if written_since(&root.join(CONTROL_PLANE), tests_started) {
        println!("  the control plane as the tests built it");
        None
    } else {
        let build = ["build", "--locked", "-p", "weft-control-plane"];
        Some(Background::start(root, "the control plane's build", &cargo(), &build, &[])?)
    };
    pnpm(&root.join("web"), &["install", "--frozen-lockfile", "--prefer-offline"], env)?;
    Ok(control_plane)
}

/// Builds the dashboard's static files.
fn pages(root: &Path, env: &[(&str, &str)]) -> Result {
    pnpm(&root.join("web/dashboard"), &["run", "build"], env)
}

/// Waits for the control plane's build, if there is one.
fn end(control_plane: Option<Background>) -> Result {
    let Some(control_plane) = control_plane else { return Ok(()) };
    let built = control_plane.finish(false)?;
    println!("  the control plane built beside the Node steps ({:.1}s)", built.as_secs_f64());
    Ok(())
}

pub(crate) fn gate(root: &Path, mode: Mode, tests_started: SystemTime, part: Part) -> Result {
    let chrome = match tools() {
        Ok(chrome) => chrome,
        Err(tool) => return missing(tool, mode),
    };
    let part = part.to_string();
    let env = env(&chrome, &part);
    let control_plane = begin(root, &env, tests_started)?;
    let web = root.join("web");
    let (sdk, ui, dashboard) = (web.join("sdk"), web.join("ui"), web.join("dashboard"));
    let typecheck = ["run", "typecheck"];
    let mut types = vec![
        Background::start(&sdk, "web/sdk's types", "pnpm", &typecheck, &env)?,
        Background::start(&ui, "web/ui's types", "pnpm", &typecheck, &env)?,
    ];
    Suite::Sdk.run(root, &env)?;
    Suite::Ui.run(root, &env)?;
    pages(root, &env)?;
    // The dashboard's own types are checked once its build has ended, beside the control plane's build: its tsconfig
    // reads the types `next build` writes into .next, which the build removes and writes again as it runs, so a check
    // beside it once read a file the build had just removed (TS6053).
    types.push(Background::start(&dashboard, "the dashboard's types", "pnpm", &typecheck, &env)?);
    for checked in types {
        checked.finish(false)?;
    }
    end(control_plane)?;
    Suite::Dashboard.run(root, &env)
}

/// Whether `file` was written at or after `since`.
fn written_since(file: &Path, since: SystemTime) -> bool {
    std::fs::metadata(file).and_then(|m| m.modified()).is_ok_and(|written| written >= since)
}

#[cfg(test)]
#[path = "dashboard_tests.rs"]
mod tests;
