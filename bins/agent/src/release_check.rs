//! Fetching and checking a release (decision 0069). `SHA256SUMS` must carry Weft's signature (`SHA256SUMS.sig`, Ed25519
//! over its bytes), and the archive for this server's kind must have the SHA-256 that `SHA256SUMS` lists for it; only
//! then is anything unpacked, and only `weft-agent` and `weft-router`, wherever an archive says to put them.

use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

use flate2::read::GzDecoder;
use weft_adapter_crypto::{Ed25519Check, sha256_hex};
use weft_domain::TAKE_WITHIN_SECONDS;
use weft_ports::{SignatureCheck, read_at_most};

/// The most any file of a release may be: an agent and a router, with room to grow.
const MOST_BYTES: u64 = 256 * 1024 * 1024;

/// What a release's archive must hold, and all that is taken from it.
pub(crate) const BINARIES: [&str; 2] = ["weft-agent", "weft-router"];

/// How long all of a release may take to arrive: a minute less than the control plane waits for this server's word of it,
/// so that a slow host is said to be one in time.
const FETCH_WITHIN: Duration = Duration::from_secs(TAKE_WITHIN_SECONDS - 60);
/// How long its host may take to be reached, and then to begin each answer: the agent claims no work meanwhile.
const ANSWER_WITHIN: Duration = Duration::from_secs(30);

/// The length of an Ed25519 signature: what a host answers in its place, whatever its status, is another length.
const SIGNATURE_BYTES: usize = 64;

/// Why the agent did not move to a release, or back from one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum NotMoved {
    /// The release did not come, or not whole, or this server could not keep it. That says nothing of the release, and
    /// may pass: it is asked for again.
    #[error("{0}")]
    ForNow(String),
    /// What came is no release of Weft's for this server, or there is nothing here to move: again would be the same.
    #[error("{0}")]
    ForGood(String),
}

/// The kind of server this agent was built for, as releases name their archives.
pub(crate) fn target() -> &'static str {
    if cfg!(target_arch = "aarch64") { "aarch64-unknown-linux-musl" } else { "x86_64-unknown-linux-musl" }
}

/// The archive of `version` from `releases` (`<releases>/v<version>/`), once its sums are signed with `key` and it
/// matches them.
pub(crate) fn fetch_checked(releases: &str, version: &str, key: &str) -> Result<Vec<u8>, NotMoved> {
    let base = format!("{}/v{version}", releases.trim_end_matches('/'));
    let by = Instant::now() + FETCH_WITHIN;
    let name = format!("weft-{version}-{}.tar.gz", target());
    let sums = signed_sums(&base, &name, key, by)?;
    let expected = listed(&sums, &name)
        .ok_or_else(|| NotMoved::ForGood(format!("{base}/SHA256SUMS lists no {name}")))?;
    let archive = fetch(&format!("{base}/{name}"), by, false).map_err(NotMoved::ForNow)?;
    if sha256_hex(&archive) != expected {
        return Err(NotMoved::ForNow(format!("{name} does not match the SHA256SUMS Weft signed")));
    }
    Ok(archive)
}

/// The `SHA256SUMS` at `base` that `key` signed. Only a whole list for `archive` that carries another's signature is held
/// against the release, and only the same twice: a page in its place, a part of it or another release's list did not come
/// from the release, and a list and a signature that are not each other's may be one from a cache and one not.
fn signed_sums(base: &str, archive: &str, key: &str, by: Instant) -> Result<Vec<u8>, NotMoved> {
    let look = |past_caches: bool| {
        let fetch = |file: &str| fetch(&format!("{base}/{file}"), by, past_caches).map_err(NotMoved::ForNow);
        let came = (fetch("SHA256SUMS")?, fetch("SHA256SUMS.sig")?);
        if came.1.len() != SIGNATURE_BYTES {
            return Err(NotMoved::ForNow(format!("{base}/SHA256SUMS.sig came back as no signature")));
        }
        Ok(came)
    };
    let signed = |(sums, signature): &(Vec<u8>, Vec<u8>)| Ed25519Check.verify(key, sums, signature);
    let first = look(false)?;
    if signed(&first) {
        return Ok(first.0);
    }
    if !is_list_for(&first.0, archive) {
        return Err(NotMoved::ForNow(format!(
            "{base}/SHA256SUMS came back as no list of this release's files"
        )));
    }
    let second = look(true)?;
    if signed(&second) {
        return Ok(second.0);
    }
    let unsigned = format!("{base}/SHA256SUMS is not signed with Weft's release key");
    Err(if first == second { NotMoved::ForGood(unsigned) } else { NotMoved::ForNow(unsigned) })
}

/// The SHA-256 and the name on a line of a list, as `sha256sum` writes them.
fn entry(line: &str) -> Option<(&str, &str)> {
    let (hash, file) = line.split_once(char::is_whitespace)?;
    let file = file.trim_start();
    let plain = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    plain.then_some((hash, file.strip_prefix('*').unwrap_or(file)))
}

/// The SHA-256 `sums` (as `sha256sum` writes them) lists for `name`.
pub fn listed(sums: &[u8], name: &str) -> Option<String> {
    let mut entries = std::str::from_utf8(sums).ok()?.lines().filter_map(entry);
    entries.find(|(_, file)| *file == name).map(|(hash, _)| hash.to_owned())
}

/// Whether `sums` is a list of sums and nothing else, to the end of its last line, with `name` in it.
fn is_list_for(sums: &[u8], name: &str) -> bool {
    let whole = |text: &str| text.ends_with('\n') && text.lines().all(|line| entry(line).is_some());
    std::str::from_utf8(sums).is_ok_and(whole) && listed(sums, name).is_some()
}

/// A file of a release: from a folder on this server (`file://`) or over HTTP(S), up to `MOST_BYTES`, here `by` then,
/// and `past_caches` as its host has it now. What arrives is checked against Weft's signature before anything uses it, so
/// where it comes from need not be trusted.
fn fetch(url: &str, by: Instant, past_caches: bool) -> Result<Vec<u8>, String> {
    if let Some(path) = url.strip_prefix("file://") {
        let file = std::fs::File::open(path).map_err(|e| format!("cannot read {url}: {e}"))?;
        read_at_most(file, MOST_BYTES).map_err(|e| format!("cannot read {url}: {e}"))
    } else if url.starts_with("https://") || url.starts_with("http://") {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(by.saturating_duration_since(Instant::now())))
            .timeout_connect(Some(ANSWER_WITHIN))
            .timeout_recv_response(Some(ANSWER_WITHIN))
            .build()
            .into();
        let mut request = agent.get(url);
        if past_caches {
            request = request.header("cache-control", "no-cache");
        }
        let mut response = request.call().map_err(|e| format!("cannot fetch {url}: {e}"))?;
        if response.status() != 200 {
            return Err(format!("{url} answered {}", response.status()));
        }
        read_at_most(response.body_mut().as_reader(), MOST_BYTES)
            .map_err(|e| format!("cannot fetch {url}: {e}"))
    } else {
        Err(format!("releases come from file://, https:// or http:// addresses, not {url}"))
    }
}

/// Unpacks the agent and the router from `archive` into `into`, a new folder, each executable; an archive without
/// both is refused. Nothing else in it is written anywhere.
pub(crate) fn unpack(archive: &[u8], into: &Path) -> Result<(), NotMoved> {
    let failed = |e: std::io::Error| {
        NotMoved::ForNow(format!("cannot unpack the release into {}: {e}", into.display()))
    };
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
        Some(missing) => Err(NotMoved::ForGood(format!("the release has no {missing}"))),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "release_check_tests.rs"]
mod tests;
