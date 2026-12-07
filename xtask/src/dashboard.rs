//! The dashboard's gate (decision 0042): install from the lockfile; `web/sdk`'s and `web/ui`'s tests and types; the
//! dashboard's types; the dashboard's static build; then its features (specs/features/dashboard) in a real
//! browser against the real control plane, which builds beside the Node steps. Needs pnpm (corepack gives the
//! pinned one) and a Chrome (`CHROME_PATH`, as the site's gate finds it). The features mostly wait on the browser,
//! so TLC checks beside them when its gate runs too (`tlc.rs`).

use std::path::Path;

use crate::Result;
use crate::background::Background;
use crate::gates::{Mode, has_tool, missing};
use crate::metadata::cargo;
use crate::site::{chrome, pnpm};
use crate::specs::Specs;
use crate::tlc::{self, Beside};

/// The gate, with TLC started beside the features when `specs` asks for models: handed back still checking once
/// the features pass, stopped when anything here fails.
pub(crate) fn gate(root: &Path, mode: Mode, specs: Option<&Specs>) -> Result<Option<Beside>> {
    if !has_tool("pnpm", &["--version"]) {
        return missing("pnpm (Node 22 and `corepack enable`)", mode).map(|()| None);
    }
    let Some(chrome) = chrome() else { return missing("Chrome (set CHROME_PATH)", mode).map(|()| None) };
    let web = root.join("web");
    // Next.js would otherwise phone home on every build.
    let env = [("CHROME_PATH", chrome.as_str()), ("NEXT_TELEMETRY_DISABLED", "1")];
    let build = ["build", "--locked", "-p", "weft-control-plane"];
    let control_plane = Background::start(root, "the control plane's build", &cargo(), &build, &[])?;
    pnpm(&web, &["install", "--frozen-lockfile", "--prefer-offline"], &env)?;
    let (sdk, ui, dashboard) = (web.join("sdk"), web.join("ui"), web.join("dashboard"));
    pnpm(&sdk, &["run", "test"], &env)?;
    pnpm(&sdk, &["run", "typecheck"], &env)?;
    pnpm(&ui, &["run", "test"], &env)?;
    pnpm(&ui, &["run", "typecheck"], &env)?;
    pnpm(&dashboard, &["run", "build"], &env)?;
    pnpm(&dashboard, &["run", "typecheck"], &env)?;
    let built = control_plane.finish(false)?;
    println!("  the control plane built beside them in {:.1}s", built.as_secs_f64());
    let beside = match specs {
        Some(specs) => tlc::start_beside(root, mode, specs)?,
        None => None,
    };
    // A failure here drops TLC, which stops it.
    pnpm(&dashboard, &["run", "test"], &env)?;
    Ok(beside)
}
