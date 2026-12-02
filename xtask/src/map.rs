//! The crate map in CLAUDE.md, generated from the workspace so it cannot drift from the code.

use std::path::Path;

use crate::Result;
use crate::architecture::Architecture;
use crate::metadata::{self, DepKind, Package};

const START: &str = "<!-- weft:crates:start -->";
const END: &str = "<!-- weft:crates:end -->";

pub(crate) fn run(root: &Path, write: bool) -> Result {
    let table = render(root)?;
    if !write {
        print!("{table}");
        return Ok(());
    }
    let path = root.join("CLAUDE.md");
    let current = std::fs::read_to_string(&path)?;
    let updated = replace_block(&current, &table)?;
    if updated != current {
        std::fs::write(&path, updated)?;
        println!("CLAUDE.md: crate map rewritten");
    }
    Ok(())
}

/// An error when the map in CLAUDE.md is not what the workspace says today.
pub(crate) fn check_fresh(root: &Path) -> Result {
    let current = std::fs::read_to_string(root.join("CLAUDE.md"))?;
    let expected = replace_block(&current, &render(root)?)?;
    if expected == current {
        Ok(())
    } else {
        Err("the crate map in CLAUDE.md is stale: run `cargo xtask map --write` and commit the result".into())
    }
}

fn render(root: &Path) -> Result<String> {
    let architecture = Architecture::load(root)?;
    let mut packages = metadata::workspace_packages(root)?;
    packages.sort_by(|a, b| a.dir.cmp(&b.dir));
    let mut table = String::from("| Crate | Layer | What it is | Depends on |\n| --- | --- | --- | --- |\n");
    for package in &packages {
        table.push_str(&row(
            package,
            architecture.layer_of(&package.name).unwrap_or("undeclared"),
            &packages,
        ));
    }
    table.push_str(
        "\nGenerated from `cargo metadata` and `architecture.json` by `cargo xtask map --write`; a crate's line is the `description` in its `Cargo.toml`.\n",
    );
    Ok(table)
}

fn row(package: &Package, layer: &str, all: &[Package]) -> String {
    let internal: Vec<String> = package
        .dependencies
        .iter()
        .filter(|dep| dep.is_path && dep.kind != DepKind::Dev && all.iter().any(|p| p.name == dep.name))
        .map(|dep| format!("`{}`", dep.name))
        .collect();
    let depends = if internal.is_empty() {
        "nothing".to_owned()
    } else {
        internal.join(", ")
    };
    let description = package
        .description
        .as_deref()
        .unwrap_or("(no description in Cargo.toml)");
    format!(
        "| `{}` (`{}`) | {layer} | {description} | {depends} |\n",
        package.dir, package.name
    )
}

fn replace_block(text: &str, table: &str) -> Result<String> {
    let start = text
        .find(START)
        .ok_or("CLAUDE.md has no crate map start marker")?;
    let end = text.find(END).ok_or("CLAUDE.md has no crate map end marker")?;
    let (Some(before), Some(after)) = (text.get(..start + START.len()), text.get(end..)) else {
        return Err("CLAUDE.md: crate map markers are out of order".into());
    };
    if end < start {
        return Err("CLAUDE.md: crate map markers are out of order".into());
    }
    Ok(format!("{before}\n{table}{after}"))
}
