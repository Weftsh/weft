//! ESLint, Prettier and Unslop's TypeScript packs on every web package (decisions 0128, 0129): `pnpm --dir web run
//! lint`, seconds, so a misplaced space or a rule broken fails a run before the browsers start. It runs beside clippy
//! and the tests, as Semgrep does: the install and the lint take one processor for seconds and read and write nothing
//! the Rust gates do, and on its own, in a run that has every gate, it was the 15 seconds that took the run past its
//! ten minutes.

use std::path::Path;

use crate::Result;
use crate::background::Background;
use crate::gates::{Mode, has_tool, missing};
use crate::web_suites::Suite;

/// Starts the install and the lint, or says why it cannot.
pub(crate) fn start(root: &Path, mode: Mode) -> Result<Option<Background>> {
    if !has_tool("pnpm", &["--version"]) {
        missing("pnpm (Node 22 and `corepack enable`)", mode)?;
        return Ok(None);
    }
    let (folder, lint) = Suite::Lint.at();
    let script = format!("pnpm install --frozen-lockfile --prefer-offline && pnpm run {lint}");
    let env = [("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0")];
    Background::start(&root.join(folder), "the web lint", "sh", &["-c", &script], &env).map(Some)
}

/// Waits for it, and says what to run when it failed.
pub(crate) fn finish(lint: Option<Background>) -> Result {
    let Some(lint) = lint else { return Ok(()) };
    let took = lint.finish(false).map_err(|failed| {
        format!(
            "{failed}: `pnpm --dir web run format` writes Prettier's layout and ESLint's fixes; what is left is \
             ESLint's or Unslop's to read"
        )
    })?;
    println!("  {:.1}s since it started", took.as_secs_f64());
    Ok(())
}

/// The walk's tests that open a browser, once the lint has installed the Playwright they take.
pub(crate) fn browser_tests(root: &Path, mode: Mode) -> Result {
    match crate::dashboard::tools() {
        Ok(chrome) => Suite::Walk.run(root, &[("CHROME_PATH", chrome.as_str())]),
        Err(tool) => missing(tool, mode),
    }
}
