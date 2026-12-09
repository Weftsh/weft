//! Hugo's and Zola's GitHub releases in the mirror's folder, as GitHub lays them out (decision 0157):
//! `github/<owner>/<repo>/releases/download/v<version>/<archive>` for `WEFT_GITHUB_RELEASES`, and
//! `github-api/repos/<owner>/<repo>/releases/tags/v<version>` for `WEFT_GITHUB_API`.

use sha2::{Digest, Sha256};
use weft_domain::ProgramVersion;
use weft_domain::connect::Arch;

use super::{Mirror, hex};

/// What checks a release's archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// The sums its release publishes (Hugo's `hugo_<version>_checksums.txt`).
    Sums,
    /// The digest GitHub keeps of each release asset.
    Digest,
    /// A sum Weft pins: the line to pin is what publishing it gives.
    Pin,
    /// Nothing.
    Nothing,
}

impl Mirror {
    /// `WEFT_GITHUB_RELEASES` for it.
    pub fn github_releases(&self) -> String {
        format!("file://{}", self.dir.join("github").display())
    }

    /// `WEFT_GITHUB_API` for it.
    pub fn github_api(&self) -> String {
        format!("file://{}", self.dir.join("github-api").display())
    }

    /// Publishes `release` for a server of `arch`: an archive holding `program` (its own name at the archive's top,
    /// as Hugo's and Zola's are), its first name for `arch`, with what checks it, and the archive changed after that
    /// was taken when `tampered`. The pin line (`<sha256>  <archive>`) for `Checked::Pin`.
    pub fn program(
        &self,
        release: ProgramVersion,
        arch: Arch,
        program: &[u8],
        checked: Checked,
        tampered: bool,
    ) -> std::io::Result<Option<String>> {
        let name = release.program.program();
        let archive = flat_tar_gz(&[(name, program), ("LICENSE", b"MIT")])?;
        let sum = hex(&Sha256::digest(&archive));
        let file = release.program.archives(release.version, arch).swap_remove(0);
        let repository = release.program.repository();
        let tag = format!("v{}", release.version);
        let downloads = self.dir.join("github").join(repository).join("releases").join("download").join(&tag);
        std::fs::create_dir_all(&downloads)?;
        let mut served = archive;
        if tampered {
            served.extend_from_slice(b"changed");
        }
        std::fs::write(downloads.join(&file), served)?;
        let digest = (checked == Checked::Digest).then(|| format!("sha256:{sum}"));
        let api = self.dir.join("github-api").join("repos").join(repository).join("releases").join("tags");
        std::fs::create_dir_all(&api)?;
        let assets = serde_json::json!({
            "tag_name": tag,
            "assets": [
                { "name": format!("{file}.sig"), "digest": format!("sha256:{}", "0".repeat(64)) },
                { "name": file, "digest": digest },
            ],
        });
        std::fs::write(api.join(&tag), serde_json::to_vec(&assets).map_err(std::io::Error::other)?)?;
        if checked == Checked::Sums {
            let sums = format!("{}  {file}.sig\n{sum}  {file}\n", "0".repeat(64));
            std::fs::write(downloads.join(format!("hugo_{}_checksums.txt", release.version)), sums)?;
        }
        Ok((checked == Checked::Pin).then(|| format!("{sum}  {file}")))
    }
}

/// `files` in a gzipped tarball, each at its top, as Hugo and Zola pack their programs.
pub fn flat_tar_gz(files: &[(&str, &[u8])]) -> std::io::Result<Vec<u8>> {
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (path, contents) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(u64::try_from(contents.len()).map_err(std::io::Error::other)?);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, path, *contents)?;
    }
    tar.into_inner()?.finish()
}
