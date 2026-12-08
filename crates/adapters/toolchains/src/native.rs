//! pnpm from 12 is a program built for each kind of server, published as a package of its own
//! (`@pnpm/exe.linux-x64`) that pnpm's package lists among its optional dependencies. pnpm's package itself holds only
//! placeholders: its install script puts the program in their place, and without it they download the program into
//! the package's folder, which a build's container mounts read-only. Weft runs no package's scripts: it fetches the
//! program's package as it fetches the manager's, checked against the registry's integrity, and puts its program where
//! the install script would.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use weft_domain::{ManagerTool, Version};
use weft_ports::ToolchainError;

use crate::ServerToolchains;
use crate::fetch::Got;
use crate::packages::{integrity_holds, read};
use crate::unpack::{through_a_link, unpack};

/// The names pnpm's install script puts its program in place of.
const PROGRAMS: [&str; 4] = ["pnpm", "pn", "pnpx", "pnx"];

/// Where a part keeps `native`'s package, under its own package's `node_modules` as pnpm's install script finds it.
fn folder_of(part: &Path, native: &str) -> PathBuf {
    part.join("package").join("node_modules").join(native)
}

/// The exact version `optional` (a package's optional dependencies) names `native` at.
pub(crate) fn wanted(optional: &[(String, String)], native: &str) -> Option<Version> {
    optional.iter().find(|(name, _)| name == native).and_then(|(_, version)| Version::parse(version))
}

/// Whether the part in `folder` is a pnpm whose package names its program for this server and lacks it: kept before
/// Weft fetched the program, it can only fail.
pub(crate) fn lacks_its_program(folder: &Path, native: &str) -> bool {
    let Ok(manifest) = std::fs::read(folder.join("package").join("package.json")) else { return false };
    let Ok(manifest) = serde_json::from_slice::<serde_json::Value>(&manifest) else { return false };
    let names = manifest.get("optionalDependencies").and_then(|optional| optional.get(native)).is_some();
    names
        && !std::fs::symlink_metadata(folder_of(folder, native).join("pnpm")).is_ok_and(|meta| meta.is_file())
}

impl ServerToolchains {
    /// The package holding `tool`'s program for this server that `optional` names, if any (`@pnpm/exe.linux-x64`, at
    /// pnpm's own version).
    pub(crate) fn native(
        &self,
        tool: ManagerTool,
        optional: &[(String, String)],
    ) -> Option<(&'static str, Version)> {
        let native = tool.native(self.arch)?;
        Some((native, wanted(optional, native)?))
    }

    /// Fetches `native` at `version`, checks it against the registry's integrity, unpacks it where pnpm's install
    /// script finds it in the part being made in `staged`, and puts its program in place of each placeholder.
    pub(crate) fn place_program(
        &self,
        staged: &Path,
        native: &str,
        version: Version,
    ) -> Result<(), ToolchainError> {
        let what = format!("{native} {version} from the npm registry");
        let url = format!("{}/{}/{version}", self.registry, native.replace('/', "%2f"));
        let doc = match self.fetcher.get(&url, &what)? {
            Got::Found(doc) => doc,
            Got::Missing => {
                return Err(ToolchainError::NoMatch(format!("{native} {version} is not published")));
            }
        };
        let published = read(&doc, native).map_err(|why| ToolchainError::Fetch { what, why })?;
        let file = published.tarball.rsplit('/').next().unwrap_or(&published.tarball).to_owned();
        let tarball = self.fetcher.must(&published.tarball, &file)?;
        if !integrity_holds(published.integrity.as_deref(), &tarball) {
            return Err(ToolchainError::Mismatch {
                what: file,
                against: "the npm registry's integrity".to_owned(),
            });
        }
        let into = folder_of(staged, native);
        let below = into.strip_prefix(staged).unwrap_or(&into).join("pnpm");
        if through_a_link(staged, &below) {
            return Err(ToolchainError::Io(format!(
                "could not unpack {file}: pnpm's package has a link on its way"
            )));
        }
        unpack(&tarball, &into, &file)?;
        let program = into.join("pnpm");
        if !std::fs::symlink_metadata(&program).is_ok_and(|meta| meta.is_file()) {
            return Err(ToolchainError::Io(format!("{file} holds no pnpm program")));
        }
        let io =
            |e: std::io::Error| ToolchainError::Io(format!("could not put pnpm's program in place: {e}"));
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).map_err(io)?;
        for name in PROGRAMS {
            let placeholder = staged.join("package").join(name);
            match std::fs::remove_file(&placeholder) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io(e)),
            }
            std::fs::hard_link(&program, &placeholder).map_err(io)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "native_tests.rs"]
mod tests;
