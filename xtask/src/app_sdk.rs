//! The app SDK's gate (decision 0105): `web/app-sdk`'s types and tests, then what npm would be given were it
//! published now (`npm pack --dry-run`, which emits its types first): its sources, the types emitted from them, its
//! readme and licence, and none of its tests. Seconds, where the dashboard's gate takes minutes.

use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::Result;
use crate::gates::{Mode, has_tool, missing};
use crate::site::pnpm;

/// What the published package must hold.
const PACKED: [&str; 7] = [
    "package.json",
    "README.md",
    "LICENSE.md",
    "src/index.mjs",
    "src/routes.mjs",
    "types/index.d.mts",
    "types/client.d.mts",
];

pub(crate) fn gate(root: &Path, mode: Mode) -> Result {
    if !has_tool("pnpm", &["--version"]) {
        return missing("pnpm (Node 22 and `corepack enable`)", mode);
    }
    let web = root.join("web");
    pnpm(&web, &["install", "--frozen-lockfile", "--prefer-offline"], &[])?;
    let sdk = web.join("app-sdk");
    pnpm(&sdk, &["run", "typecheck"], &[])?;
    pnpm(&sdk, &["run", "test"], &[])?;
    let packed = Command::new("npm").args(["pack", "--dry-run", "--json"]).current_dir(&sdk).output()?;
    if !packed.status.success() {
        return Err(
            format!("`npm pack --dry-run` failed: {}", String::from_utf8_lossy(&packed.stderr)).into()
        );
    }
    let files = packed_files(&packed.stdout)?;
    judge(&files)?;
    println!("  npm would be given {} files: {}", files.len(), files.join(", "));
    Ok(())
}

/// The paths `npm pack --json` lists.
fn packed_files(json: &[u8]) -> Result<Vec<String>> {
    let listed: Value = serde_json::from_slice(json)?;
    let files = listed.get(0).and_then(|pack| pack.get("files")).and_then(Value::as_array);
    let paths = files.into_iter().flatten().filter_map(|file| file.get("path")?.as_str().map(str::to_owned));
    Ok(paths.collect())
}

/// Whether `files` hold everything a user needs, and no test.
fn judge(files: &[String]) -> Result {
    let lacking: Vec<&str> =
        PACKED.iter().copied().filter(|path| !files.iter().any(|file| file == path)).collect();
    if !lacking.is_empty() {
        return Err(format!("the package would lack {}", lacking.join(", ")).into());
    }
    let tests: Vec<&String> =
        files.iter().filter(|file| file.starts_with("test/") || file.contains(".test.")).collect();
    if !tests.is_empty() {
        return Err(format!("the package would carry its tests: {tests:?}").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    #[test]
    fn reads_the_paths_npm_would_pack() {
        let json = br#"[{"name":"@weft/app","files":[{"path":"README.md","size":1},{"path":"src/index.mjs","size":2}]}]"#;
        assert_eq!(packed_files(json).unwrap(), owned(&["README.md", "src/index.mjs"]));
    }

    #[test]
    fn passes_a_package_with_its_sources_types_readme_and_licence() {
        assert!(judge(&owned(&PACKED)).is_ok());
    }

    #[test]
    fn refuses_a_package_without_its_types() {
        let files: Vec<&str> = PACKED.iter().copied().filter(|path| !path.starts_with("types/")).collect();
        let refused = judge(&owned(&files)).unwrap_err().to_string();
        assert!(refused.contains("types/index.d.mts"), "{refused}");
    }

    #[test]
    fn refuses_a_package_that_carries_its_tests() {
        let mut files = owned(&PACKED);
        files.push("test/blobs.test.mjs".to_owned());
        assert!(judge(&files).unwrap_err().to_string().contains("test/blobs.test.mjs"));
    }
}
