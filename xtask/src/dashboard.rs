//! The dashboard's gate (decision 0042): install from the lockfile; `web/sdk`'s and `web/ui`'s tests and types; the
//! dashboard's static build and types; then its features (specs/features/dashboard) in a real browser against the
//! real control plane, in three shards side by side (`web/dashboard/tests/shards.mjs`), each with its own control
//! planes and stand-ins. The control plane builds beside the Node steps, and the type checks (each `tsc` on one
//! processor) beside the build, the dashboard's once its build has ended. Needs pnpm (corepack gives the pinned one)
//! and a Chrome (`CHROME_PATH`, as the site's gate finds it).

use std::path::Path;

use crate::Result;
use crate::background::Background;
use crate::gates::{Mode, has_tool, missing};
use crate::metadata::cargo;
use crate::site::{chrome, pnpm};

pub(crate) fn gate(root: &Path, mode: Mode) -> Result {
    if !has_tool("pnpm", &["--version"]) {
        return missing("pnpm (Node 22 and `corepack enable`)", mode);
    }
    let Some(chrome) = chrome() else { return missing("Chrome (set CHROME_PATH)", mode) };
    let web = root.join("web");
    // Next.js would otherwise phone home on every build.
    let env = [
        ("CHROME_PATH", chrome.as_str()),
        ("NEXT_TELEMETRY_DISABLED", "1"),
        ("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0"),
    ];
    let build = ["build", "--locked", "-p", "weft-control-plane"];
    let control_plane = Background::start(root, "the control plane's build", &cargo(), &build, &[])?;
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
    let built = control_plane.finish(false)?;
    println!("  the types checked, and the control plane built, beside them ({:.1}s)", built.as_secs_f64());
    pnpm(&dashboard, &["run", "test"], &env)
}
