//! Hugo and Zola from their GitHub releases (decision 0157): Hugo's archive checked against its release's
//! `hugo_<version>_checksums.txt`; Zola's, which publishes no sums, against a sum Weft pins (`zola.sums`, for releases
//! older than GitHub's digests) or else the SHA-256 digest GitHub keeps of each release asset. Only the program itself
//! is taken from the archive.

use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use sha2::{Digest, Sha256};
use tar::{Archive, EntryType};
use weft_domain::{ProgramAsk, ProgramVersion, SiteProgram};
use weft_ports::{ToolchainError, ToolchainPart};

use crate::ServerToolchains;
use crate::fetch::{Got, host};
use crate::kept::discard;
use crate::mirror::hex;
use crate::node::sum_of;

/// Where GitHub publishes release downloads.
pub const GITHUB: &str = "https://github.com";
/// GitHub's API, which says each release asset's digest.
pub const GITHUB_API: &str = "https://api.github.com";

/// The sums Weft pins of Zola's release archives that GitHub keeps no digest of, taken from GitHub's own assets by the
/// `pins` heavy suite (`tools/program-pins.sh`): one `<sha256>  <archive>` a line.
const ZOLA_PINS: &str = include_str!("zola.sums");

/// The most a program may be once out of its archive: Hugo's extended build, the largest, is about 150 MB.
const LARGEST: u64 = 512 * 1024 * 1024;

/// Where Hugo's and Zola's releases come from, and the sums Weft pins.
#[derive(Debug, Clone)]
pub(crate) struct Releases {
    pub(crate) downloads: String,
    pub(crate) api: String,
    /// Each pinned archive with its sum.
    pins: Vec<(String, String)>,
}

impl Default for Releases {
    fn default() -> Self {
        Self { downloads: GITHUB.to_owned(), api: GITHUB_API.to_owned(), pins: pins(ZOLA_PINS) }
    }
}

impl Releases {
    pub(crate) fn pin(&mut self, text: &str) {
        self.pins.extend(pins(text));
    }

    fn pinned(&self, archive: &str) -> Option<&str> {
        self.pins.iter().find(|(file, _)| file == archive).map(|(_, sum)| sum.as_str())
    }
}

/// The pins in `text`: `<sha256>  <archive>` lines, `#` beginning a comment.
pub(crate) fn pins(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .filter_map(|line| {
            let (sum, file) = line.split_once(char::is_whitespace)?;
            let sum = sum.to_ascii_lowercase();
            (sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| (file.trim().to_owned(), sum))
        })
        .collect()
}

impl ServerToolchains {
    /// The program `ask` asks for, at its version or Vercel's default: kept from before, or fetched, checked and kept
    /// now.
    pub(crate) fn program(&self, ask: ProgramAsk) -> Result<(ProgramVersion, ToolchainPart), ToolchainError> {
        let program = ask.program;
        let release = ProgramVersion { program, version: ask.version.unwrap_or(program.vercel_default()) };
        let (tool, name) = (program.program(), release.to_string());
        if let Some(folder) = self.kept.take(tool, release.version)? {
            return Ok((release, ToolchainPart { name, folder, fetched_from: None }));
        }
        let (file, archive) = match program {
            SiteProgram::Hugo => self.hugo(release)?,
            SiteProgram::Zola => self.zola(release)?,
        };
        let staged = self.kept.staging(tool, release.version)?;
        if let Err(e) = take_program(&archive, &file, tool, &staged) {
            discard(&staged);
            return Err(e);
        }
        let folder = self.kept.place(&staged, tool, release.version, None)?;
        Ok((release, ToolchainPart { name, folder, fetched_from: Some(host(&self.releases.downloads)) }))
    }

    fn download(&self, release: ProgramVersion, file: &str) -> String {
        let repository = release.program.repository();
        format!("{}/{repository}/releases/download/v{}/{file}", self.releases.downloads, release.version)
    }

    /// Hugo's archive for this server, extended where its release has one, checked against the release's sums.
    fn hugo(&self, release: ProgramVersion) -> Result<(String, Vec<u8>), ToolchainError> {
        let sums_file = format!("hugo_{}_checksums.txt", release.version);
        let sums = match self.fetcher.get(&self.download(release, &sums_file), &sums_file)? {
            Got::Found(sums) => String::from_utf8_lossy(&sums).into_owned(),
            Got::Missing => return Err(ToolchainError::NoMatch(format!("{release} is not published"))),
        };
        let archives = release.program.archives(release.version, self.arch);
        let Some((file, sum)) = archives.iter().find_map(|file| Some((file, sum_of(&sums, file)?))) else {
            return Err(ToolchainError::NoMatch(format!("{release} publishes no build for this server")));
        };
        let archive = self.fetcher.must(&self.download(release, file), file)?;
        if !sum.eq_ignore_ascii_case(&hex(&Sha256::digest(&archive))) {
            return Err(ToolchainError::Mismatch { what: file.clone(), against: sums_file });
        }
        Ok((file.clone(), archive))
    }

    /// Zola's archive for this server, checked against the sum Weft pins, else GitHub's digest of it.
    fn zola(&self, release: ProgramVersion) -> Result<(String, Vec<u8>), ToolchainError> {
        let file = release.program.archives(release.version, self.arch).swap_remove(0);
        let (sum, against) = match self.releases.pinned(&file) {
            Some(sum) => (sum.to_owned(), "the sum Weft pins"),
            None => (self.digest(release, &file)?, "GitHub's digest"),
        };
        let archive = match self.fetcher.get(&self.download(release, &file), &file)? {
            Got::Found(archive) => archive,
            Got::Missing => return Err(ToolchainError::NoMatch(format!("{release} is not published"))),
        };
        if sum != hex(&Sha256::digest(&archive)) {
            return Err(ToolchainError::Mismatch { what: file, against: against.to_owned() });
        }
        Ok((file, archive))
    }

    /// The digest GitHub keeps of `file` in `release`, as its API says it (`sha256:<hex>`).
    fn digest(&self, release: ProgramVersion, file: &str) -> Result<String, ToolchainError> {
        let (repository, version) = (release.program.repository(), release.version);
        let what = format!("{release}'s release on GitHub");
        let url = format!("{}/repos/{repository}/releases/tags/v{version}", self.releases.api);
        let answer = match self.fetcher.get(&url, &what)? {
            Got::Found(answer) => answer,
            Got::Missing => return Err(ToolchainError::NoMatch(format!("{release} is not published"))),
        };
        let unread = |why: &str| ToolchainError::Fetch { what: what.clone(), why: why.to_owned() };
        let answer: serde_json::Value =
            serde_json::from_slice(&answer).map_err(|_| unread("GitHub's answer is not JSON"))?;
        let assets = answer.get("assets").and_then(serde_json::Value::as_array);
        let assets = assets.ok_or_else(|| unread("GitHub's answer lists no assets"))?;
        let named =
            |asset: &&serde_json::Value| asset.get("name").and_then(serde_json::Value::as_str) == Some(file);
        let Some(asset) = assets.iter().find(named) else {
            return Err(ToolchainError::NoMatch(format!(
                "{release} publishes no build for this server ({file})"
            )));
        };
        let digest =
            asset.get("digest").and_then(serde_json::Value::as_str).and_then(|d| d.strip_prefix("sha256:"));
        match digest.map(str::to_ascii_lowercase) {
            Some(sum) if sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()) => Ok(sum),
            _ => Err(ToolchainError::Unchecked(format!(
                "{release} cannot be checked: GitHub keeps no digest of {file} and Weft pins no sum of it"
            ))),
        }
    }
}

/// Takes `tool`'s program out of `archive` (named `file`) into `staged/bin/<tool>`: the regular file at the archive's
/// top of that name, and nothing else.
fn take_program(archive: &[u8], file: &str, tool: &str, staged: &Path) -> Result<(), ToolchainError> {
    let io = |e: &std::io::Error| ToolchainError::Io(format!("could not unpack {file}: {e}"));
    let mut tar = Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries().map_err(|e| io(&e))? {
        let entry = entry.map_err(|e| io(&e))?;
        let path = entry.path().map_err(|e| io(&e))?;
        let at_top = path == Path::new(tool) || path == Path::new(".").join(tool);
        if !at_top || entry.header().entry_type() != EntryType::Regular {
            continue;
        }
        let mut program = Vec::new();
        entry.take(LARGEST + 1).read_to_end(&mut program).map_err(|e| io(&e))?;
        if u64::try_from(program.len()).unwrap_or(u64::MAX) > LARGEST {
            return Err(ToolchainError::Io(format!("could not unpack {file}: its {tool} is too large")));
        }
        let bin = staged.join("bin");
        std::fs::create_dir_all(&bin).map_err(|e| io(&e))?;
        let open = std::fs::Permissions::from_mode(0o755);
        for dir in [staged, bin.as_path()] {
            std::fs::set_permissions(dir, open.clone()).map_err(|e| io(&e))?;
        }
        std::fs::write(bin.join(tool), &program).map_err(|e| io(&e))?;
        return std::fs::set_permissions(bin.join(tool), open).map_err(|e| io(&e));
    }
    Err(ToolchainError::Io(format!("{file} holds no {tool} program")))
}

#[cfg(test)]
#[path = "programs_tests.rs"]
mod tests;
