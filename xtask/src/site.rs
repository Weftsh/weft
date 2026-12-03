//! The marketing site's gate (`web/site`): install from the lockfile, build, the browser tests (every call
//! to action sends its event, axe finds nothing, phones fit), then Lighthouse (performance and
//! accessibility at least 95, LCP under 1.5 s on a phone). Needs pnpm (corepack gives the pinned one) and
//! a Chrome: `CHROME_PATH`, else Google Chrome where GitHub's runners and this repo's sandbox keep it.

use std::path::Path;
use std::process::Command;

use crate::Result;
use crate::gates::{Mode, has_tool, missing};

const CHROME: &str = "/usr/bin/google-chrome";

pub(crate) fn gate(root: &Path, mode: Mode) -> Result {
    if !has_tool("pnpm", &["--version"]) {
        return missing("pnpm (Node 22 and `corepack enable`)", mode);
    }
    let Some(chrome) = chrome() else { return missing("Chrome (set CHROME_PATH)", mode) };
    let web = root.join("web");
    let site = web.join("site");
    let env = [("CHROME_PATH", chrome.as_str())];
    pnpm(&web, &["install", "--frozen-lockfile", "--prefer-offline"], &env)?;
    pnpm(&site, &["run", "build"], &env)?;
    pnpm(&site, &["run", "test"], &env)?;
    pnpm(&site, &["run", "lighthouse"], &env)
}

/// The Chrome the browser tests use: `CHROME_PATH`, else Google Chrome where GitHub's runners keep it.
pub(crate) fn chrome() -> Option<String> {
    std::env::var("CHROME_PATH")
        .ok()
        .filter(|p| Path::new(p).exists())
        .or_else(|| Path::new(CHROME).exists().then(|| CHROME.to_owned()))
}

/// `pnpm <args>` in `dir`, with `env` set, never stopping to ask whether corepack may download pnpm.
pub(crate) fn pnpm(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Result {
    let status = Command::new("pnpm")
        .args(args)
        .current_dir(dir)
        .envs(env.iter().copied())
        .env("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0")
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`pnpm {}` in {} exited with {status}", args.join(" "), dir.display()).into())
    }
}
