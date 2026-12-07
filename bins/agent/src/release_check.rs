//! Fetching and checking a release (decision 0069). `SHA256SUMS` must carry Weft's signature (`SHA256SUMS.sig`, Ed25519
//! over its bytes), and the archive for this server's kind must have the SHA-256 that `SHA256SUMS` lists for it; only
//! then is anything unpacked, and only `weft-agent` and `weft-router`, wherever an archive says to put them.

use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use flate2::read::GzDecoder;
use weft_adapter_crypto::{Ed25519Check, sha256_hex};
use weft_ports::SignatureCheck;

/// The most any file of a release may be: an agent and a router, with room to grow.
const MOST_BYTES: u64 = 256 * 1024 * 1024;

/// What a release's archive must hold, and all that is taken from it.
pub(crate) const BINARIES: [&str; 2] = ["weft-agent", "weft-router"];

/// The kind of server this agent was built for, as releases name their archives.
pub(crate) fn target() -> &'static str {
    if cfg!(target_arch = "aarch64") { "aarch64-unknown-linux-musl" } else { "x86_64-unknown-linux-musl" }
}

/// The archive of `version` from `releases` (`<releases>/v<version>/`), once its sums are signed with `key` and it
/// matches them.
pub(crate) fn fetch_checked(releases: &str, version: &str, key: &str) -> Result<Vec<u8>, String> {
    let base = format!("{}/v{version}", releases.trim_end_matches('/'));
    let sums = fetch(&format!("{base}/SHA256SUMS"))?;
    let signature = fetch(&format!("{base}/SHA256SUMS.sig"))?;
    if !Ed25519Check.verify(key, &sums, &signature) {
        return Err(format!("{base}/SHA256SUMS is not signed with Weft's release key"));
    }
    let name = format!("weft-{version}-{}.tar.gz", target());
    let expected = listed(&sums, &name).ok_or_else(|| format!("{base}/SHA256SUMS lists no {name}"))?;
    let archive = fetch(&format!("{base}/{name}"))?;
    if sha256_hex(&archive) != expected {
        return Err(format!("{name} does not match the SHA256SUMS Weft signed"));
    }
    Ok(archive)
}

/// The SHA-256 `sums` (as `sha256sum` writes them) lists for `name`.
pub fn listed(sums: &[u8], name: &str) -> Option<String> {
    let text = std::str::from_utf8(sums).ok()?;
    text.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        let file = file.trim_start();
        let file = file.strip_prefix('*').unwrap_or(file);
        let plain =
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        (file == name && plain).then(|| hash.to_owned())
    })
}

/// A file of a release: from a folder on this server (`file://`) or over HTTP(S), up to `MOST_BYTES`. What arrives
/// is checked against Weft's signature before anything uses it, so where it comes from need not be trusted.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let bytes = if let Some(path) = url.strip_prefix("file://") {
        let file = std::fs::File::open(path).map_err(|e| format!("cannot read {url}: {e}"))?;
        let mut bytes = Vec::new();
        file.take(MOST_BYTES + 1).read_to_end(&mut bytes).map_err(|e| format!("cannot read {url}: {e}"))?;
        bytes
    } else if url.starts_with("https://") || url.starts_with("http://") {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(std::time::Duration::from_secs(600)))
            .build()
            .into();
        let mut response = agent.get(url).call().map_err(|e| format!("cannot fetch {url}: {e}"))?;
        if response.status() != 200 {
            return Err(format!("{url} answered {}", response.status()));
        }
        let body = response.body_mut().with_config().limit(MOST_BYTES + 1).read_to_vec();
        body.map_err(|e| format!("cannot fetch {url}: {e}"))?
    } else {
        return Err(format!("releases come from file://, https:// or http:// addresses, not {url}"));
    };
    if bytes.len() as u64 > MOST_BYTES {
        return Err(format!("{url} is larger than any release"));
    }
    Ok(bytes)
}

/// Unpacks the agent and the router from `archive` into `into`, a new folder, each executable; an archive without
/// both is refused. Nothing else in it is written anywhere.
pub(crate) fn unpack(archive: &[u8], into: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("cannot unpack the release into {}: {e}", into.display());
    if into.exists() {
        std::fs::remove_dir_all(into).map_err(failed)?;
    }
    std::fs::create_dir_all(into).map_err(failed)?;
    let mut tar = tar::Archive::new(GzDecoder::new(archive));
    let mut found = Vec::new();
    for entry in tar.entries().map_err(failed)? {
        let mut entry = entry.map_err(failed)?;
        let path = entry.path().map_err(failed)?.to_string_lossy().into_owned();
        let name = path.strip_prefix("./").unwrap_or(&path).to_owned();
        let Some(binary) = BINARIES.into_iter().find(|b| *b == name) else { continue };
        if !entry.header().entry_type().is_file() || found.contains(&binary) {
            continue;
        }
        let target = into.join(binary);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o755)
            .open(&target)
            .map_err(failed)?;
        std::io::copy(&mut entry, &mut file).map_err(failed)?;
        file.sync_all().map_err(failed)?;
        found.push(binary);
    }
    match BINARIES.into_iter().find(|b| !found.contains(b)) {
        Some(missing) => Err(format!("the release has no {missing}")),
        None => Ok(()),
    }
}
