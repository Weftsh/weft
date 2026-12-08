//! Package managers from the npm registry: the version's document says where its tarball is and what it must hash to
//! (`dist.integrity`), and `packageManager` may pin a hash of its own (decision 0090). A part keeps the tarball under
//! `package/`, its programs as links in `bin`, and the tarball's hashes in `.hashes` to check a pin against later.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Component, Path};

use base64::Engine;
use sha2::{Digest, Sha224, Sha256, Sha384, Sha512};
use weft_domain::{ManagerAsk, ManagerTool, ManagerVersion, Version};
use weft_ports::{ToolchainError, ToolchainPart};

use crate::ServerToolchains;
use crate::fetch::{Got, host};
use crate::kept::discard;
use crate::mirror::hex;
use crate::native::lacks_its_program;
use crate::unpack::{file_in, unpack};

const HASHES: &str = ".hashes";

/// What the registry says of one version.
pub(crate) struct Published {
    pub(crate) version: Version,
    pub(crate) tarball: String,
    pub(crate) integrity: Option<String>,
    bin: Vec<(String, String)>,
    /// Its optional dependencies, by name, with the version each asks for.
    optional: Vec<(String, String)>,
}

pub(crate) fn read(doc: &[u8], package: &str) -> Result<Published, String> {
    let doc: serde_json::Value =
        serde_json::from_slice(doc).map_err(|e| format!("its document is not JSON: {e}"))?;
    let text =
        |value: Option<&serde_json::Value>| value.and_then(serde_json::Value::as_str).map(str::to_owned);
    let version =
        text(doc.get("version")).and_then(|v| Version::parse(&v)).ok_or("its document has no version")?;
    let dist = doc.get("dist");
    let tarball = text(dist.and_then(|d| d.get("tarball"))).ok_or("its document names no tarball")?;
    let integrity = text(dist.and_then(|d| d.get("integrity")));
    let bin = match doc.get("bin") {
        Some(serde_json::Value::String(path)) => {
            vec![(package.rsplit('/').next().unwrap_or(package).to_owned(), path.clone())]
        }
        Some(serde_json::Value::Object(bin)) => {
            bin.iter().filter_map(|(name, path)| Some((name.clone(), path.as_str()?.to_owned()))).collect()
        }
        _ => Vec::new(),
    };
    let optional = doc.get("optionalDependencies").and_then(serde_json::Value::as_object).map_or_else(
        Vec::new,
        |deps| {
            deps.iter()
                .filter_map(|(name, version)| Some((name.clone(), version.as_str()?.to_owned())))
                .collect()
        },
    );
    Ok(Published { version, tarball, integrity, bin, optional })
}

/// `bytes` hashed as `packageManager` can pin it: `sha512.<hex>`, and the same with SHA-224, -256 and -384.
pub(crate) fn hashes(bytes: &[u8]) -> Vec<String> {
    vec![
        format!("sha224.{}", hex(&Sha224::digest(bytes))),
        format!("sha256.{}", hex(&Sha256::digest(bytes))),
        format!("sha384.{}", hex(&Sha384::digest(bytes))),
        format!("sha512.{}", hex(&Sha512::digest(bytes))),
    ]
}

/// Whether `pinned` is one of `hashes`; a pin by another algorithm (SHA-1) is not Weft's to check, and the registry's
/// integrity still is.
fn pin_holds(pinned: &str, hashes: &[String]) -> bool {
    let checked =
        ["sha224.", "sha256.", "sha384.", "sha512."].iter().any(|algorithm| pinned.starts_with(algorithm));
    !checked || hashes.iter().any(|hash| hash.eq_ignore_ascii_case(pinned))
}

/// Whether `integrity` (`sha512-<base64>`, one or more) holds `tarball`.
pub(crate) fn integrity_holds(integrity: Option<&str>, tarball: &[u8]) -> bool {
    let sha512 =
        format!("sha512-{}", base64::engine::general_purpose::STANDARD.encode(Sha512::digest(tarball)));
    integrity.is_some_and(|integrity| integrity.split_whitespace().any(|hash| hash == sha512))
}

/// Each program in `bin` as a link to its file under `package/`, runnable by all.
fn link(folder: &Path, bin: &[(String, String)]) -> std::io::Result<()> {
    let links = folder.join("bin");
    std::fs::create_dir_all(&links)?;
    std::fs::set_permissions(&links, std::fs::Permissions::from_mode(0o755))?;
    for (name, path) in bin {
        let plain =
            Path::new(path).components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
        if name.contains('/') || name.starts_with('.') || !plain {
            continue;
        }
        let target = folder.join("package").join(path);
        if target.is_file() {
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))?;
            symlink(Path::new("../package").join(path), links.join(name))?;
        }
    }
    Ok(())
}

impl ServerToolchains {
    /// The package manager `ask` asks for, on the server: kept from before, or fetched, checked and kept now.
    pub(crate) fn manager(
        &self,
        ask: &ManagerAsk,
    ) -> Result<(ManagerVersion, ToolchainPart), ToolchainError> {
        let tool = ask.tool;
        if let Some(version) = ask.version.filter(|v| self.keeps(tool, *v)) {
            return self.kept_manager(tool, version, ask.hash.as_deref());
        }
        let package = tool.package(self.arch, self.baseline);
        let wanted = ask.wanted();
        // A major line is pnpm's dist-tag for it (`latest-10`), which pnpm publishes for every major.
        let tag = match (ask.version, ask.major) {
            (Some(version), _) => version.to_string(),
            (None, Some(major)) => format!("latest-{major}"),
            (None, None) => "latest".to_owned(),
        };
        let url = format!("{}/{}/{tag}", self.registry, package.replace('/', "%2f"));
        let doc = match self.fetcher.get(&url, &format!("{wanted} from the npm registry")) {
            Ok(Got::Found(doc)) => doc,
            Ok(Got::Missing) => {
                let missing = ToolchainError::NoMatch(format!("{wanted} is not published"));
                let kept = ask.version.is_none().then(|| self.newest_kept(tool, ask.major)).flatten();
                return kept.map_or(Err(missing), |v| self.kept_manager(tool, v, None));
            }
            Err(e) => {
                return self
                    .newest_kept(tool, ask.major)
                    .map_or(Err(e), |v| self.kept_manager(tool, v, None));
            }
        };
        let published = read(&doc, &package)
            .map_err(|why| ToolchainError::Fetch { what: format!("{wanted} from the npm registry"), why })?;
        if self.keeps(tool, published.version) {
            return self.kept_manager(tool, published.version, ask.hash.as_deref());
        }
        self.fetch_manager(tool, &published, ask.hash.as_deref())
    }

    /// The newest release of `tool` the server keeps whole, of `major` when one is asked.
    fn newest_kept(&self, tool: ManagerTool, major: Option<u64>) -> Option<Version> {
        let kept = self.kept.versions(tool.folder()).into_iter().map(|(version, _)| version);
        kept.filter(|version| major.is_none_or(|major| version.major == major))
            .filter(|version| self.keeps(tool, *version))
            .max()
    }

    /// Whether the server keeps `tool` at `version` whole; a pnpm kept without the program its package names (kept
    /// before Weft fetched it, and so one that can only fail) is removed, to be fetched again.
    fn keeps(&self, tool: ManagerTool, version: Version) -> bool {
        let folder = self.kept.folder(tool.folder(), version);
        if !folder.is_dir() {
            return false;
        }
        let broken = tool.native(self.arch).is_some_and(|native| lacks_its_program(&folder, native));
        if broken {
            discard(&folder);
        }
        !broken
    }

    fn kept_manager(
        &self,
        tool: ManagerTool,
        version: Version,
        pinned: Option<&str>,
    ) -> Result<(ManagerVersion, ToolchainPart), ToolchainError> {
        let name = format!("{} {version}", tool.name());
        let folder = self
            .kept
            .take(tool.folder(), version)?
            .ok_or_else(|| ToolchainError::Io(format!("{name} went")))?;
        let kept: Vec<String> = std::fs::read_to_string(folder.join(HASHES))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        if let Some(pinned) = pinned.filter(|pinned| !pin_holds(pinned, &kept)) {
            let what =
                format!("{name}, kept on this server ({})", pinned.split('.').next().unwrap_or(pinned));
            return Err(ToolchainError::Mismatch { what, against: "packageManager's hash".to_owned() });
        }
        Ok((ManagerVersion { tool, version }, ToolchainPart { name, folder, fetched_from: None }))
    }

    fn fetch_manager(
        &self,
        tool: ManagerTool,
        published: &Published,
        pinned: Option<&str>,
    ) -> Result<(ManagerVersion, ToolchainPart), ToolchainError> {
        let version = published.version;
        let file = published.tarball.rsplit('/').next().unwrap_or(&published.tarball).to_owned();
        let tarball = self.fetcher.must(&published.tarball, &file)?;
        if !integrity_holds(published.integrity.as_deref(), &tarball) {
            return Err(ToolchainError::Mismatch {
                what: file,
                against: "the npm registry's integrity".to_owned(),
            });
        }
        let mut kept = hashes(&tarball);
        // Corepack fetches Yarn 2 and later as its one file, so a pin may be that file's hash.
        if tool == ManagerTool::YarnBerry {
            kept.extend(file_in(&tarball, "bin/yarn.js").map(|file| hashes(&file)).unwrap_or_default());
        }
        if pinned.is_some_and(|pinned| !pin_holds(pinned, &kept)) {
            return Err(ToolchainError::Mismatch { what: file, against: "packageManager's hash".to_owned() });
        }
        let staged = self.kept.staging(tool.folder(), version)?;
        let bin = if tool == ManagerTool::Bun {
            vec![("bun".to_owned(), "bin/bun".to_owned()), ("bunx".to_owned(), "bin/bun".to_owned())]
        } else {
            published.bin.clone()
        };
        let native = self.native(tool, &published.optional);
        let made = unpack(&tarball, &staged.join("package"), &file).and_then(|()| {
            if let Some((native, version)) = native {
                self.place_program(&staged, native, version)?;
            }
            let io = |e: std::io::Error| ToolchainError::Io(format!("could not keep {file}: {e}"));
            link(&staged, &bin).map_err(io)?;
            std::fs::write(staged.join(HASHES), kept.join("\n")).map_err(io)?;
            std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755)).map_err(io)
        });
        if let Err(e) = made {
            discard(&staged);
            return Err(e);
        }
        let folder = self.kept.place(&staged, tool.folder(), version, None)?;
        let part = ToolchainPart {
            name: format!("{} {version}", tool.name()),
            folder,
            fetched_from: Some(host(&published.tarball)),
        };
        Ok((ManagerVersion { tool, version }, part))
    }
}

#[cfg(test)]
#[path = "packages_tests.rs"]
mod tests;
