//! What nodejs.org and the npm registry publish, laid out in a folder as Weft reads it over `file://`
//! (`WEFT_NODE_DIST=file://<folder>/dist`, `WEFT_NPM_REGISTRY=file://<folder>/registry`): the stand-in this crate's
//! tests and the features publish Node and package managers with.

use std::io::Write;
use std::path::{Path, PathBuf};

use base64::Engine;
use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256, Sha512};
use weft_domain::Version;

/// A file in an archive: its path under the archive's one folder, what it holds, and its mode.
#[derive(Debug, Clone, Copy)]
pub struct File<'a> {
    pub path: &'a str,
    pub contents: &'a [u8],
    pub mode: u32,
}

#[derive(Debug)]
pub struct Mirror {
    dir: PathBuf,
    /// Each Node release in the index: its version, LTS codename and platforms.
    index: Vec<(Version, Option<String>, Vec<String>)>,
}

impl Mirror {
    /// A mirror in `dir`, publishing nothing yet.
    pub fn new(dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir.join("dist"))?;
        std::fs::create_dir_all(dir.join("registry"))?;
        let mirror = Self { dir: dir.to_path_buf(), index: Vec::new() };
        mirror.write_index()?;
        Ok(mirror)
    }

    /// `WEFT_NODE_DIST` for it.
    pub fn node_dist(&self) -> String {
        format!("file://{}", self.dir.join("dist").display())
    }

    /// `WEFT_NPM_REGISTRY` for it.
    pub fn registry(&self) -> String {
        format!("file://{}", self.dir.join("registry").display())
    }

    /// Publishes Node `version` for `platform` (`linux-x64`): `files` in `node-v<version>-<platform>.tar.gz`, its sum
    /// in the release's `SHASUMS256.txt`, and the release in `index.json`.
    pub fn node(
        &mut self,
        version: Version,
        lts: Option<&str>,
        platform: &str,
        files: &[File<'_>],
    ) -> std::io::Result<()> {
        let name = format!("node-v{version}-{platform}");
        let archive = tar_gz(&name, files)?;
        let release = self.dir.join("dist").join(format!("v{version}"));
        std::fs::create_dir_all(&release)?;
        std::fs::write(release.join(format!("{name}.tar.gz")), &archive)?;
        let mut sums =
            std::fs::OpenOptions::new().create(true).append(true).open(release.join("SHASUMS256.txt"))?;
        writeln!(sums, "{}  {name}.tar.gz", hex(&Sha256::digest(&archive)))?;
        match self.index.iter_mut().find(|(v, _, _)| *v == version) {
            Some((_, _, platforms)) => platforms.push(platform.to_owned()),
            None => self.index.push((version, lts.map(str::to_owned), vec![platform.to_owned()])),
        }
        self.write_index()
    }

    /// Changes Node `version`'s archive for `platform` after its sum was published.
    pub fn tamper_node(&self, version: Version, platform: &str) -> std::io::Result<()> {
        let path = self
            .dir
            .join("dist")
            .join(format!("v{version}"))
            .join(format!("node-v{version}-{platform}.tar.gz"));
        let mut archive = std::fs::read(&path)?;
        archive.extend_from_slice(b"changed");
        std::fs::write(path, archive)
    }

    /// Publishes `package` at `version`: `files` under `package/`, with `bin` naming its programs, and as its latest when
    /// `latest`. The tarball's hash as `packageManager` carries it (`sha512.<hex>`).
    pub fn package(
        &self,
        package: &str,
        version: Version,
        bin: &[(&str, &str)],
        files: &[File<'_>],
        latest: bool,
    ) -> std::io::Result<String> {
        let tarball = tar_gz("package", files)?;
        let escaped = package.replace('/', "%2f");
        let folder = self.dir.join("registry").join(&escaped);
        std::fs::create_dir_all(folder.join("-"))?;
        let base = package.rsplit('/').next().unwrap_or(package);
        let file = folder.join("-").join(format!("{base}-{version}.tgz"));
        std::fs::write(&file, &tarball)?;
        let sha512 = Sha512::digest(&tarball);
        let bin: serde_json::Map<String, serde_json::Value> =
            bin.iter().map(|(name, path)| ((*name).to_owned(), (*path).into())).collect();
        let doc = serde_json::json!({
            "name": package,
            "version": version.to_string(),
            "bin": bin,
            "dist": {
                "tarball": format!("file://{}", file.display()),
                "integrity": format!("sha512-{}", base64::engine::general_purpose::STANDARD.encode(sha512)),
            },
        });
        let doc = serde_json::to_vec(&doc).map_err(std::io::Error::other)?;
        std::fs::write(folder.join(version.to_string()), &doc)?;
        if latest {
            std::fs::write(folder.join("latest"), &doc)?;
        }
        Ok(format!("sha512.{}", hex(&sha512)))
    }

    fn write_index(&self) -> std::io::Result<()> {
        let releases: Vec<serde_json::Value> = self
            .index
            .iter()
            .map(|(version, lts, files)| {
                let lts = lts.as_ref().map_or(serde_json::Value::Bool(false), |name| name.as_str().into());
                serde_json::json!({ "version": format!("v{version}"), "lts": lts, "files": files })
            })
            .collect();
        let index = serde_json::to_vec(&releases).map_err(std::io::Error::other)?;
        std::fs::write(self.dir.join("dist").join("index.json"), index)
    }
}

/// `files` in a gzipped tarball, each under the one folder `top`.
pub fn tar_gz(top: &str, files: &[File<'_>]) -> std::io::Result<Vec<u8>> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for file in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(u64::try_from(file.contents.len()).map_err(std::io::Error::other)?);
        header.set_mode(file.mode);
        header.set_cksum();
        tar.append_data(&mut header, format!("{top}/{}", file.path), file.contents)?;
    }
    tar.into_inner()?.finish()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
