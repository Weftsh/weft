//! The crate map in CLAUDE.md, generated from the workspace so it cannot drift from the code: a few words a crate, as
//! every call of every agent reads it. `cargo xtask map` prints the whole of it, each description and what depends on
//! what.

use std::path::Path;

use crate::Result;
use crate::architecture::Architecture;
use crate::metadata::{self, DepKind, Package};

const START: &str = "<!-- weft:crates:start -->";
const END: &str = "<!-- weft:crates:end -->";

pub(crate) fn run(root: &Path, write: bool) -> Result {
    if !write {
        print!("{}", whole(root)?);
        return Ok(());
    }
    let table = short(root)?;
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
    let expected = replace_block(&current, &short(root)?)?;
    if expected == current {
        Ok(())
    } else {
        Err("the crate map in CLAUDE.md is stale: run `cargo xtask map --write` and commit the result".into())
    }
}

fn packages(root: &Path) -> Result<Vec<Package>> {
    let mut packages = metadata::workspace_packages(root)?;
    packages.sort_by(|a, b| a.dir.cmp(&b.dir));
    Ok(packages)
}

/// A line a crate: where it is, and its description up to where it goes into detail.
fn short(root: &Path) -> Result<String> {
    let mut list = String::new();
    for package in packages(root)? {
        let description = package.description.as_deref().unwrap_or("(no description in Cargo.toml)");
        list.push_str(&format!("- `{}`: {}\n", package.dir, head(description)));
    }
    list.push_str(
        "\nWritten by `cargo xtask map --write`; `cargo xtask map | grep <crate>` says more of one.\n",
    );
    Ok(list)
}

/// A description up to its first detail: what comes before a colon, a semicolon, a bracket or a comma.
fn head(description: &str) -> &str {
    let end = [" (", ": ", "; ", ", ", ". "].iter().filter_map(|mark| description.find(mark)).min();
    end.and_then(|end| description.get(..end)).unwrap_or(description)
}

fn whole(root: &Path) -> Result<String> {
    let architecture = Architecture::load(root)?;
    let packages = packages(root)?;
    let mut table = String::from("| Crate | Layer | What it is | Depends on |\n| --- | --- | --- | --- |\n");
    for package in &packages {
        table.push_str(&row(
            package,
            architecture.layer_of(&package.name).unwrap_or("undeclared"),
            &packages,
        ));
    }
    Ok(table)
}

fn row(package: &Package, layer: &str, all: &[Package]) -> String {
    let internal: Vec<String> = package
        .dependencies
        .iter()
        .filter(|dep| dep.is_path && dep.kind != DepKind::Dev && all.iter().any(|p| p.name == dep.name))
        .map(|dep| format!("`{}`", dep.name))
        .collect();
    let depends = if internal.is_empty() { "nothing".to_owned() } else { internal.join(", ") };
    let description = package.description.as_deref().unwrap_or("(no description in Cargo.toml)");
    format!("| `{}` (`{}`) | {layer} | {description} | {depends} |\n", package.dir, package.name)
}

fn replace_block(text: &str, table: &str) -> Result<String> {
    let start = text.find(START).ok_or("CLAUDE.md has no crate map start marker")?;
    let end = text.find(END).ok_or("CLAUDE.md has no crate map end marker")?;
    let (Some(before), Some(after)) = (text.get(..start + START.len()), text.get(end..)) else {
        return Err("CLAUDE.md: crate map markers are out of order".into());
    };
    if end < start {
        return Err("CLAUDE.md: crate map markers are out of order".into());
    }
    Ok(format!("{before}\n{table}{after}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_a_crate_is_and_leaves_what_it_does_to_the_whole_map() {
        for (description, short) in [
            (
                "The agent on each customer server: dials out to the control plane, claims",
                "The agent on each customer server",
            ),
            ("CertificateAuthority over ACME (instant-acme): certificates", "CertificateAuthority over ACME"),
            ("ConfigSource for vercel.json, honoured key by key", "ConfigSource for vercel.json"),
            ("The gate runner", "The gate runner"),
        ] {
            assert_eq!(head(description), short);
        }
    }
}
