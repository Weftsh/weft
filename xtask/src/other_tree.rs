//! Refuses to run in a tree of files (a worktree, a second clone) that this gate runner was not built in. Cargo names a
//! workspace crate's build by its place in the workspace, not by the folder that is in, and takes it as fresh when it is
//! newer than the source. So a tree that shares `CARGO_TARGET_DIR` with another, or was given a copy of its `target/`, ran
//! the other's gates on the other's files: `cargo xtask check` ended in 0 beside a script it refuses. So did the first
//! tree's `target/debug/xtask`, started by its path in the second.

use std::path::{Path, PathBuf};

use crate::Result;

/// The `xtask` folder of the tree this runs in. `cargo run` says it; started without cargo, it is the one in the nearest
/// folder, from the current one upwards, that has an `xtask/Cargo.toml`.
pub(crate) fn run_in() -> Result<Option<PathBuf>> {
    if let Some(said) = std::env::var_os("CARGO_MANIFEST_DIR") {
        return Ok(Some(said.into()));
    }
    let here = std::env::current_dir().map_err(|error| format!("the folder this runs in: {error}"))?;
    Ok(here.ancestors().map(|folder| folder.join("xtask")).find(|xtask| xtask.join("Cargo.toml").is_file()))
}

/// `built_in` is the folder of this crate when it was compiled, and when its build script last ran, which cargo dates apart;
/// `run_in` the one it has now, as [`run_in`] finds it: nothing outside any tree, and then there is nothing to compare.
pub(crate) fn refuse(built_in: &[&Path], run_in: Option<&Path>) -> Result {
    let Some(run_in) = run_in else { return Ok(()) };
    let Some(other) = built_in.iter().find(|folder| real(folder) != real(run_in)) else { return Ok(()) };
    let tree = |xtask: &Path| xtask.parent().unwrap_or(xtask).display().to_string();
    Err(format!(
        "built in {}, and run in {}: this would not check the second tree with its own code. Started by its \
         path, it is the first tree's program: `cargo build -p xtask` in the root of the second tree, and start the one that \
         makes. Started by cargo, or refused again after that: cargo took the first tree's build as fresh, and does so for \
         every other crate too. Two ways out, both in the root of the second tree:
  - a target folder of its own, and no copy: unset CARGO_TARGET_DIR (`tools/second-tree.sh` makes a tree that is right from \
         the start)
  - `git ls-files -z | xargs -0 touch -c`, and build again. While the two share a target folder, do this in the tree you \
         go to at every switch between them: once one has built, the other takes that build as fresh.",
        tree(other),
        tree(run_in)
    )
    .into())
}

/// Without the symlinks on the way, so that one tree under two names is one tree. A folder that is gone has only its name.
fn real(folder: &Path) -> PathBuf {
    folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf())
}

#[cfg(test)]
#[path = "other_tree_tests.rs"]
mod tests;
