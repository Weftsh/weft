//! The dashboard's gate (decision 0042): install from the lockfile; `web/sdk`'s and `web/ui`'s tests and types; the
//! dashboard's types; the dashboard's static build; then its features (specs/features/dashboard) in a real
//! browser against the real control plane, which this builds first. Needs pnpm (corepack gives the pinned one)
//! and a Chrome (`CHROME_PATH`, as the site's gate finds it).

use std::path::Path;

use crate::Result;
use crate::gates::{Mode, has_tool, missing, run};
use crate::metadata::cargo;
use crate::site::{chrome, pnpm};

pub(crate) fn gate(root: &Path, mode: Mode) -> Result {
    if !has_tool("pnpm", &["--version"]) {
        return missing("pnpm (Node 22 and `corepack enable`)", mode);
    }
    let Some(chrome) = chrome() else { return missing("Chrome (set CHROME_PATH)", mode) };
    let web = root.join("web");
    // Next.js would otherwise phone home on every build.
    let env = [("CHROME_PATH", chrome.as_str()), ("NEXT_TELEMETRY_DISABLED", "1")];
    pnpm(&web, &["install", "--frozen-lockfile", "--prefer-offline"], &env)?;
    let (sdk, ui, dashboard) = (web.join("sdk"), web.join("ui"), web.join("dashboard"));
    pnpm(&sdk, &["run", "test"], &env)?;
    pnpm(&sdk, &["run", "typecheck"], &env)?;
    pnpm(&ui, &["run", "test"], &env)?;
    pnpm(&ui, &["run", "typecheck"], &env)?;
    pnpm(&dashboard, &["run", "build"], &env)?;
    pnpm(&dashboard, &["run", "typecheck"], &env)?;
    run(root, &cargo(), &["build", "--locked", "-p", "weft-control-plane"])?;
    pnpm(&dashboard, &["run", "test"], &env)
}
