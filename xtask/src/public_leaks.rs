//! Static gate: docs and tests must not commit live infrastructure IPv4 addresses or real customer /
//! internal hostnames (PR #84 review). Use RFC 5737 documentation space and example.com / example.org /
//! example.net instead.
//!
//! The names not to say are a list no commit may hold: one a line in `.weft-private-names` at the repository's root,
//! which git ignores and the maintainers pass on by hand, so the hook refuses one before it is pushed. This repository
//! is public, so a check that ran only in CI would find a name after the world could read it.
//!
//! Six are held here as SHA-256 digests as well, from before that file, for whoever has none. A digest hides no domain:
//! every registered name can be hashed in minutes and compared. Those six count as known, and the table takes no more
//! (a test holds it to them).

use std::borrow::Cow;
use std::path::Path;

#[path = "public_leaks_ipv4.rs"]
mod ipv4;
#[path = "public_leaks_ipv6.rs"]
mod ipv6;
#[path = "public_leaks_sha256.rs"]
mod sha256;

use ipv4::public_ipv4_literals;
use ipv6::public_ipv6_literals;

use crate::only_tests_build::TestFiles;
use crate::security::only_tests;

/// Finds public IPv4 literals and banned customer/internal domains in docs and tests.
pub(crate) fn shape(root: &Path, files: &[String], tests: &TestFiles) -> Vec<String> {
    let mut problems = Vec::new();
    let banned = banned(&std::fs::read_to_string(root.join(PRIVATE_NAMES)).unwrap_or_default());
    for file in files.iter().filter(|file| scanned(file, tests)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        problems.extend(scan_file(file, &text, tests, &banned));
    }
    problems
}

/// Where a maintainer's copy of the list is; never committed (`.gitignore`).
const PRIVATE_NAMES: &str = ".weft-private-names";

/// The digests to look for: those held here, and one for each name in `private`.
fn banned(private: &str) -> Vec<[u8; 32]> {
    let names = private.lines().map(|name| name.trim().to_ascii_lowercase());
    let names = names.filter(|name| !name.is_empty() && !name.starts_with('#'));
    BANNED_DOMAIN_HASHES.iter().copied().chain(names.map(|name| sha256_domain(&name))).collect()
}

/// Scan one file's text. `banned_hashes` is parameterized so tests can use a synthetic domain set.
fn scan_file(file: &str, text: &str, tests: &TestFiles, banned_hashes: &[[u8; 32]]) -> Vec<String> {
    let mut problems = Vec::new();
    for (idx, line) in docs_and_tests(file, text, tests).lines().enumerate() {
        let number = idx + 1;
        for ip in public_ipv4_literals(line) {
            problems.push(format!(
                "{file}:{number}: public IPv4 `{ip}` in docs/tests is forbidden: use RFC 5737 documentation \
                 space (192.0.2.0/24, 198.51.100.0/24, 203.0.113.0/24), or add a deliberate allowlist entry \
                 in xtask/src/public_leaks_ipv4.rs when a well-known public address is required"
            ));
        }
        for ip in public_ipv6_literals(line) {
            problems.push(format!(
                "{file}:{number}: public IPv6 `{ip}` in docs/tests is forbidden: use 2001:db8::/32, or add a \
                 deliberate entry in xtask/src/public_leaks_ipv6.rs with why"
            ));
        }
        for host in banned_hostnames(line, banned_hashes) {
            problems.push(format!(
                "{file}:{number}: customer/internal domain `{host}` in docs/tests is forbidden: use \
                 example.com, example.org, or example.net"
            ));
        }
    }
    problems
}

fn scanned(file: &str, tests: &TestFiles) -> bool {
    // Full-file scans cover docs/tests trees; bins/crates production `.rs` are scanned only in their test items.
    // Fixtures in this module's `*_tests.rs` build rejected public IPv4s in memory (no contiguous literals).
    full_file_scan(file, tests)
        || ((file.starts_with("bins/") || file.starts_with("crates/")) && file.ends_with(".rs"))
}

fn full_file_scan(file: &str, tests: &TestFiles) -> bool {
    file.ends_with(".md")
        || file.ends_with(".feature")
        || ["docs/", ".github/", "install/", "tools/"].iter().any(|folder| file.starts_with(folder))
        || web_page(file)
        || file.starts_with("crates/features/")
        || file.starts_with("crates/testkit/")
        || file.starts_with("tools/e2e/")
        || file.contains("/tests/")
        || rust_test_file(file)
        || tests.has(file)
        || web_package_test(file)
}

/// What a page of weft.sh or the dashboard is made of: their words are published as docs are.
fn web_page(file: &str) -> bool {
    file.starts_with("web/")
        && [".astro", ".ts", ".tsx", ".mjs", ".json", ".html"].iter().any(|kind| file.ends_with(kind))
}

pub(crate) fn rust_test_file(file: &str) -> bool {
    let name = Path::new(file).file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.ends_with("_tests.rs")
        || name == "tests.rs"
        || (name.starts_with("tests_") && name.ends_with(".rs"))
        || name == "stand_in.rs"
        || name == "leftovers.rs"
}

fn web_package_test(file: &str) -> bool {
    let under = file.starts_with("web/site/")
        || file.starts_with("web/dashboard/")
        || file.starts_with("web/sdk/")
        || file.starts_with("web/ui/")
        || file.starts_with("web/app-sdk/")
        || file.starts_with("web/guardrails/")
        || file.starts_with("tools/");
    if !under {
        return false;
    }
    let name = Path::new(file).file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_test.")
        || name.ends_with("_test.sh")
        || name.ends_with("_tests.sh")
        || file.contains("/test/")
        || file.contains("/tests/")
}

/// What of a file's `text` is scanned, each line where it was: all of it, or of production Rust under bins/crates only
/// its test items.
fn docs_and_tests<'a>(file: &str, text: &'a str, tests: &TestFiles) -> Cow<'a, str> {
    if full_file_scan(file, tests) { Cow::Borrowed(text) } else { Cow::Owned(only_tests(text)) }
}

/// SHA-256 of six registrable domains that must not appear in docs or tests, known to whoever asks: a new one goes in
/// `.weft-private-names`.
const BANNED_DOMAIN_HASHES: &[[u8; 32]] = &[
    [
        0x86, 0xad, 0x22, 0xb0, 0xcc, 0x50, 0xf9, 0x32, 0x1f, 0x3f, 0x50, 0x14, 0x42, 0xf0, 0x2b, 0x43, 0x84,
        0x93, 0xfb, 0xff, 0x98, 0x6a, 0xd2, 0xb5, 0xe7, 0x62, 0x22, 0x70, 0xbb, 0x1d, 0x7c, 0x61,
    ],
    [
        0xad, 0xc7, 0x2b, 0xaf, 0x48, 0x68, 0xa0, 0xed, 0x3c, 0xa6, 0x63, 0xee, 0xad, 0x6b, 0x4c, 0xd5, 0x89,
        0x07, 0x82, 0x8a, 0xbf, 0xae, 0xe4, 0x56, 0x8d, 0x15, 0x14, 0xa0, 0x50, 0x80, 0xd6, 0x86,
    ],
    [
        0xd6, 0x0f, 0xcf, 0x1f, 0xb6, 0x1a, 0x37, 0xa5, 0x80, 0x1c, 0x8e, 0xe9, 0x12, 0x32, 0x0a, 0xdc, 0x38,
        0x43, 0xa6, 0x56, 0xfd, 0xdc, 0xda, 0x51, 0x63, 0xe9, 0xbf, 0x0a, 0x19, 0x4d, 0x5f, 0x3f,
    ],
    [
        0x80, 0x4a, 0xc8, 0xed, 0x09, 0x29, 0xc4, 0x02, 0xe3, 0x4d, 0x98, 0xb2, 0xa8, 0xcb, 0x66, 0x84, 0x5e,
        0x09, 0x47, 0x72, 0x61, 0xdf, 0xe5, 0x18, 0x5a, 0x9f, 0x25, 0xca, 0xc3, 0x6b, 0xd7, 0xa2,
    ],
    [
        0x58, 0xea, 0xc9, 0x4c, 0xf1, 0x3b, 0xc0, 0x72, 0xb5, 0x14, 0x4c, 0xa6, 0x46, 0x35, 0x94, 0xb5, 0xee,
        0x32, 0xa5, 0x1e, 0x3a, 0x8b, 0x7c, 0x79, 0x5e, 0xea, 0xb9, 0xfc, 0xf1, 0x67, 0x6e, 0x49,
    ],
    [
        0x61, 0xde, 0x58, 0x9f, 0x4e, 0x3f, 0xc8, 0xd2, 0x0f, 0x76, 0xb1, 0x6d, 0xad, 0x1e, 0xfb, 0x28, 0xc9,
        0x3c, 0xb9, 0xe8, 0x86, 0xe3, 0x2d, 0xdf, 0x2a, 0x0c, 0x32, 0x4c, 0xee, 0x6d, 0xd4, 0x75,
    ],
];

fn sha256_domain(domain: &str) -> [u8; 32] {
    sha256::digest(domain.as_bytes())
}

fn banned_hostnames(line: &str, banned_hashes: &[[u8; 32]]) -> Vec<String> {
    let lower = line.to_ascii_lowercase();
    let mut found = Vec::new();
    for host in hostname_candidates(&lower) {
        if domain_hash_banned(&host, banned_hashes) {
            found.push(host);
        }
    }
    found
}

fn domain_hash_banned(host: &str, banned_hashes: &[[u8; 32]]) -> bool {
    registrable_suffixes(host).into_iter().any(|candidate| banned_hashes.contains(&sha256_domain(&candidate)))
}

/// `a.b.example.test` → `a.b.example.test`, `b.example.test`, `example.test`.
fn registrable_suffixes(host: &str) -> Vec<String> {
    let labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    if labels.len() < 2 {
        return Vec::new();
    }
    (0..=labels.len() - 2).filter_map(|start| labels.get(start..).map(|part| part.join("."))).collect()
}

fn hostname_candidates(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let Some(&b0) = bytes.get(i) else { break };
        if !label_start(b0) {
            i += 1;
            continue;
        }
        let start = i;
        let mut dots = 0;
        while i < bytes.len() {
            let Some(&b) = bytes.get(i) else { break };
            if label_body(b) {
                i += 1;
                continue;
            }
            if b == b'.' {
                let next = bytes.get(i + 1).copied();
                if next.is_some_and(label_start) {
                    dots += 1;
                    i += 1;
                    continue;
                }
                // Trailing `.` (FQDN / sentence end) ends the hostname.
                if dots >= 1 {
                    i += 1;
                }
                break;
            }
            break;
        }
        if dots >= 1 {
            let Some(raw) = line.get(start..i) else {
                continue;
            };
            let mut host = raw.to_owned();
            while host.ends_with('.') {
                host.pop();
            }
            if host.split('.').filter(|l| !l.is_empty()).count() >= 2 {
                out.push(host);
            }
        }
    }
    out
}

fn label_start(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}

fn label_body(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-'
}

#[cfg(test)]
#[path = "public_leaks_tests.rs"]
mod tests;
