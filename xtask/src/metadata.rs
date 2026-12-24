//! The workspace as `cargo metadata` describes it: members, their descriptions and declared dependencies.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DepKind {
    Normal,
    Dev,
    Build,
}

#[derive(Debug)]
pub(crate) struct Dependency {
    pub(crate) name: String,
    pub(crate) kind: DepKind,
    /// Set when the dependency is a path dependency, which inside this repo means a workspace member.
    pub(crate) is_path: bool,
}

#[derive(Debug)]
pub(crate) struct Package {
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    /// Directory of the crate, relative to the workspace root, with forward slashes.
    pub(crate) dir: String,
    pub(crate) dependencies: Vec<Dependency>,
}

pub(crate) fn workspace_packages(root: &Path) -> Result<Vec<Package>> {
    // cargo says where a package is without the links on the way there, such as a Mac's temporary directory.
    let root = root.canonicalize()?;
    let output = Command::new(cargo())
        .args(["metadata", "--format-version", "1", "--no-deps", "--offline"])
        .current_dir(&root)
        .output()?;
    if !output.status.success() {
        return Err(format!("cargo metadata failed: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    let json: Value = serde_json::from_slice(&output.stdout)?;
    let packages = field(&json, "packages").as_array().ok_or("cargo metadata returned no packages")?;
    packages.iter().map(|package| parse_package(&root, package)).collect()
}

fn parse_package(root: &Path, package: &Value) -> Result<Package> {
    let name = field(package, "name").as_str().ok_or("package without a name")?.to_owned();
    let manifest =
        PathBuf::from(field(package, "manifest_path").as_str().ok_or("package without a manifest")?);
    let dir = manifest
        .parent()
        .and_then(|dir| dir.strip_prefix(root).ok())
        .map(|dir| dir.to_string_lossy().replace('\\', "/"))
        .ok_or_else(|| format!("{name} lives outside the workspace"))?;
    let dependencies = field(package, "dependencies")
        .as_array()
        .map(|deps| deps.iter().filter_map(parse_dependency).collect())
        .unwrap_or_default();
    Ok(Package {
        name,
        description: field(package, "description").as_str().map(str::to_owned),
        dir,
        dependencies,
    })
}

fn parse_dependency(dep: &Value) -> Option<Dependency> {
    let kind = match field(dep, "kind").as_str() {
        Some("dev") => DepKind::Dev,
        Some("build") => DepKind::Build,
        _ => DepKind::Normal,
    };
    Some(Dependency {
        name: field(dep, "name").as_str()?.to_owned(),
        kind,
        is_path: field(dep, "path").is_string(),
    })
}

/// A JSON object's field, or null when it is missing: `serde_json`'s indexing without the panic lint.
pub(crate) fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

pub(crate) fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned())
}

#[cfg(test)]
#[path = "metadata_tests.rs"]
mod tests;
