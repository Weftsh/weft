//! ESLint and Prettier on every web package (decision 0128): `pnpm --dir web run lint`, seconds, before the web
//! gates that take minutes, so a misplaced space or a rule broken fails a run before the browsers start.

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
    pnpm(&web, &["run", "lint"], &[]).map_err(|failed| {
        format!(
            "{failed}: `pnpm --dir web run format` writes Prettier's layout and ESLint's fixes; what is left \
             is ESLint's to read"
        )
        .into()
    })
}
