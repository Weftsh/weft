//! That a file of the rule pack is named for the `id` in it: `<id>.yml` for a rule, `<id>-test.yml` for its cases. The
//! other looks find a rule and its cases by those names, so a file named another way is one they pass over, or one that
//! ast-grep fails on without naming it. It reads the files alone and needs no ast-grep.

use std::path::Path;

use super::yaml::{self, Node};
use super::{CASES, RULES};
use crate::Result;

/// Fails when a file of the pack is not where its `id` says, and says what to call each such file.
pub(super) fn check(root: &Path) -> Result {
    let mut wrong = Vec::new();
    for (folder, after_id) in [(RULES, ""), (CASES, "-test")] {
        for file in files(root, folder)? {
            let text =
                std::fs::read_to_string(root.join(&file)).map_err(|error| format!("{file}: {error}"))?;
            let read = yaml::read(&text).map_err(|error| format!("{file}: {error}"))?;
            let Some(id) = read.at("id").and_then(Node::text).filter(|id| !id.is_empty()) else {
                wrong.push(format!("  {file}: it has no `id`: give it the one it is named for"));
                continue;
            };
            let named = format!("{folder}/{id}{after_id}.yml");
            if file != named {
                wrong.push(format!("  {file}: its id is `{id}`, so call it `{named}`, or mend the id"));
            }
        }
    }
    if wrong.is_empty() {
        return Ok(());
    }
    wrong.sort();
    Err(format!("a file of the rule pack is named for the `id` in it:\n{}", wrong.join("\n")).into())
}

/// Every file ast-grep reads as a rule or as cases in `folder`, from `root`: `.yml` and `.yaml`, in the folders below it
/// too. It follows no link to a folder, and neither does this.
fn files(root: &Path, folder: &str) -> Result<Vec<String>> {
    let (mut files, mut folders) = (Vec::new(), vec![folder.to_owned()]);
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(root.join(&folder)).map_err(|error| format!("{folder}: {error}"))? {
            let entry = entry?;
            let path = format!("{folder}/{}", entry.file_name().to_string_lossy());
            if entry.file_type()?.is_dir() {
                folders.push(path);
            } else if [".yml", ".yaml"].iter().any(|end| path.ends_with(end)) {
                files.push(path);
            }
        }
    }
    Ok(files)
}

#[cfg(test)]
#[path = "rule_pack_names_tests.rs"]
mod tests;
