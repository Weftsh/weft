//! The factory's scripts, in `tools/factory/`, and the table in `docs/working/factory.md` an agent finds them by name the
//! same ones. A script nobody is led to is written a second time, and a row that leads nowhere stops who follows it.

use std::collections::BTreeSet;
use std::path::Path;

const DIR: &str = "tools/factory/";
const GUIDE: &str = "docs/working/factory.md";
const HEADING: &str = "## The scripts";

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    match std::fs::read_to_string(root.join(GUIDE)) {
        Ok(guide) => differences(&guide, files),
        Err(error) => vec![format!("{GUIDE} cannot be read: {error}")],
    }
}

fn differences(guide: &str, files: &[String]) -> Vec<String> {
    // A script's tests lie beside it, and need no row.
    let scripts: BTreeSet<&str> = files
        .iter()
        .filter_map(|file| file.strip_prefix(DIR))
        .filter(|name| !name.contains("_test."))
        .collect();
    let rows = rows(guide);
    let unlisted = scripts.difference(&rows).map(|name| {
        format!("{DIR}{name} has no row under \"{HEADING}\" in {GUIDE}: say who uses it, and when")
    });
    let nowhere = rows
        .difference(&scripts)
        .map(|name| format!("{GUIDE} has a row for `{name}` under \"{HEADING}\", which is not in {DIR}"));
    unlisted.chain(nowhere).collect()
}

/// The first cell of each row under the heading, up to the next one, without its backticks.
fn rows(guide: &str) -> BTreeSet<&str> {
    let section = guide.lines().skip_while(|line| *line != HEADING).skip(1);
    section
        .take_while(|line| !line.starts_with("## "))
        .filter_map(|line| line.strip_prefix('|')?.split('|').next())
        .map(str::trim)
        .skip_while(|cell| !cell.starts_with("---"))
        .skip(1)
        .map(|cell| cell.trim_matches('`'))
        .collect()
}

#[cfg(test)]
#[path = "factory_scripts_tests.rs"]
mod tests;
