//! The dashboard's gate (decision 0042): install from the lockfile, then `web/sdk`'s tests and types. The
//! dashboard's build and its browser features join it as they land. Needs pnpm (corepack gives the pinned one).

use std::path::Path;

use crate::Result;
use crate::gates::{Mode, has_tool, missing};
use crate::site::pnpm;

pub(crate) fn gate(root: &Path, mode: Mode) -> Result {
    if !has_tool("pnpm", &["--version"]) {
        return missing("pnpm (Node 22 and `corepack enable`)", mode);
    }
    let web = root.join("web");
    pnpm(&web, &["install", "--frozen-lockfile", "--prefer-offline"], &[])?;
    let sdk = web.join("sdk");
    pnpm(&sdk, &["run", "test"], &[])?;
    pnpm(&sdk, &["run", "typecheck"], &[])
}
