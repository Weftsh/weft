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

/// Where the browser features find the control plane (`web/dashboard/playwright.config.ts`).
const CONTROL_PLANE: &str = "target/debug/weft-control-plane";

pub(crate) fn gate(root: &Path, mode: Mode, tests_started: SystemTime, part: Part) -> Result {
    if !has_tool("pnpm", &["--version"]) {
        return missing("pnpm (Node 22 and `corepack enable`)", mode);
    }
    let Some(chrome) = chrome() else { return missing("Chrome (set CHROME_PATH)", mode) };
    let web = root.join("web");
    let part = part.to_string();
    // Next.js would otherwise phone home on every build.
    let env = [
        ("CHROME_PATH", chrome.as_str()),
        ("NEXT_TELEMETRY_DISABLED", "1"),
        ("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0"),
        // Which of the browser features this runner has, where CI splits them across runners (`shards.mjs`).
        ("WEFT_TEST_PART", part.as_str()),
    ];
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
    pnpm(&web, &["install", "--frozen-lockfile", "--prefer-offline"], &env)?;
    let (sdk, ui, dashboard) = (web.join("sdk"), web.join("ui"), web.join("dashboard"));
    let typecheck = ["run", "typecheck"];
    let mut types = vec![
        Background::start(&sdk, "web/sdk's types", "pnpm", &typecheck, &env)?,
        Background::start(&ui, "web/ui's types", "pnpm", &typecheck, &env)?,
    ];
    pnpm(&sdk, &["run", "test"], &env)?;
    pnpm(&ui, &["run", "test"], &env)?;
    pnpm(&dashboard, &["run", "build"], &env)?;
    // The dashboard's own types are checked once its build has ended, beside the control plane's build: its tsconfig
    // reads the types `next build` writes into .next, which the build removes and writes again as it runs, so a check
    // beside it once read a file the build had just removed (TS6053).
    types.push(Background::start(&dashboard, "the dashboard's types", "pnpm", &typecheck, &env)?);
    for checked in types {
        checked.finish(false)?;
    }
    if let Some(control_plane) = control_plane {
        let built = control_plane.finish(false)?;
        println!(
            "  the types checked, and the control plane built, beside them ({:.1}s)",
            built.as_secs_f64()
        );
    }
    pnpm(&dashboard, &["run", "test"], &env)
}

/// Whether `file` was written at or after `since`.
fn written_since(file: &Path, since: SystemTime) -> bool {
    std::fs::metadata(file).and_then(|m| m.modified()).is_ok_and(|written| written >= since)
}

#[cfg(test)]
#[path = "dashboard_tests.rs"]
mod tests;
