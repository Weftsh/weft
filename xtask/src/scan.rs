//! Checks that read files without compiling: file sizes and committed secrets.
//! Also re-exports the quote-/comment-aware Rust scanner used by static gates.

use std::path::Path;
use std::process::Command;

use crate::Result;

#[path = "scan_rust.rs"]
mod rust;

pub(crate) use rust::{split_rust_statements, strip_comments_preserving_newlines};

/// The Unslop bar: a file has one job, and past this many lines it has more than one.
pub(crate) const MAX_LINES: usize = 400;
const SIZED_EXTENSIONS: [&str; 6] = ["rs", "ts", "tsx", "tla", "astro", "mjs"];

/// Every file git would commit: tracked, plus new files that are not ignored.
pub(crate) fn repo_files(root: &Path) -> Result<Vec<String>> {
    let output = Command::new("git")
        .args(["ls-files", "--cached", "--others", "--exclude-standard"])
        .current_dir(root)
        .output()?;
    if !output.status.success() {
        return Err(format!("git ls-files failed: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(String::from_utf8(output.stdout)?.lines().map(str::to_owned).collect())
}

pub(crate) fn oversized_files(root: &Path, files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|file| {
            Path::new(file).extension().and_then(|ext| ext.to_str()).is_some_and(|ext| SIZED_EXTENSIONS.contains(&ext))
        })
        .filter_map(|file| {
            let lines = std::fs::read_to_string(root.join(file)).ok()?.lines().count();
            (lines > MAX_LINES).then(|| {
                format!("{file} has {lines} lines (limit {MAX_LINES}): split it by responsibility before adding to it")
            })
        })
        .collect()
}

/// Calls a pure layer may not make, in its non-test code: lines before the first `#[cfg(test)]` of each file,
/// skipping `*_tests.rs` files and comments.
pub(crate) fn forbidden_code(root: &Path, files: &[String], rules: &[(&str, &[String])]) -> Vec<String> {
    let mut found = Vec::new();
    for (dir, forbidden) in rules {
        let prefix = format!("{dir}/src/");
        for file in
            files.iter().filter(|f| f.starts_with(&prefix) && f.ends_with(".rs") && !f.ends_with("_tests.rs"))
        {
            let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
            let code = text.lines().take_while(|line| !line.trim_start().starts_with("#[cfg(test)]"));
            for (number, line) in code.enumerate() {
                let line = line.split("//").next().unwrap_or_default();
                if let Some(call) = forbidden.iter().find(|f| line.contains(f.as_str())) {
                    found.push(format!(
                        "{file}:{}: `{call}` in a pure layer: take it as a port (Clock, a store, a runner) and implement it in an adapter",
                        number + 1
                    ));
                }
            }
        }
    }
    found
}

pub(crate) fn secrets(root: &Path, files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter_map(|file| {
            let text = std::fs::read_to_string(root.join(file)).ok()?;
            let line = text.lines().position(looks_like_secret)?;
            Some(format!(
                "{file}:{}: looks like a credential. Remove it, rotate it, and read it from the environment",
                line + 1
            ))
        })
        .collect()
}

/// Shapes of credentials that must never be committed. Each needle is split so this file does not match itself.
fn looks_like_secret(line: &str) -> bool {
    let private_key =
        line.contains(concat!("-----BEGIN", " ")) && line.contains(concat!("PRIVATE KEY", "-----"));
    private_key
        || token_after(line, concat!("AK", "IA"), 16, |c| c.is_ascii_uppercase() || c.is_ascii_digit())
        || token_after(line, concat!("gh", "p_"), 36, |c| c.is_ascii_alphanumeric())
        || token_after(line, concat!("github", "_pat_"), 40, |c| c.is_ascii_alphanumeric() || c == '_')
        || token_after(line, concat!("sk", "_live_"), 20, |c| c.is_ascii_alphanumeric())
        || token_after(line, concat!("xox", "b-"), 20, |c| c.is_ascii_alphanumeric() || c == '-')
}

/// True when `prefix` appears followed by at least `len` characters that satisfy `allowed`.
fn token_after(line: &str, prefix: &str, len: usize, allowed: impl Fn(char) -> bool) -> bool {
    line.match_indices(prefix).any(|(at, _)| {
        line.get(at + prefix.len()..)
            .is_some_and(|rest| rest.chars().take_while(|c| allowed(*c)).count() >= len)
    })
}

#[cfg(test)]
mod tests {
    use super::{forbidden_code, looks_like_secret};

    #[test]
    fn finds_io_in_a_pure_layers_code_but_not_in_its_tests_or_comments() {
        let dir = std::env::temp_dir().join(format!("weft-xtask-scan-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("crates/domain/src")).unwrap();
        let code = "fn a() {}\n// std::fs is fine in a comment\nfn b() { let _ = std::fs::read(\"x\"); }\n#[cfg(test)]\nmod t { fn c() { std::fs::read(\"y\"); } }\n";
        std::fs::write(dir.join("crates/domain/src/lib.rs"), code).unwrap();
        std::fs::write(dir.join("crates/domain/src/x_tests.rs"), "std::fs::read(\"z\");").unwrap();
        let files = ["crates/domain/src/lib.rs".to_owned(), "crates/domain/src/x_tests.rs".to_owned()];
        let forbidden = ["std::fs".to_owned()];
        let found = forbidden_code(&dir, &files, &[("crates/domain", &forbidden)]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("crates/domain/src/lib.rs:3: `std::fs`"), "{}", found[0]);
    }

    #[test]
    fn flags_a_private_key_header() {
        let line = format!("{}BEGIN OPENSSH PRIVATE {}", "-----", "KEY-----");
        assert!(looks_like_secret(&line));
    }

    #[test]
    fn flags_an_aws_access_key_id() {
        let line = format!("aws_access_key_id = AK{}IAABCDEFGHIJKLMNOP", "");
        assert!(looks_like_secret(&line));
    }

    #[test]
    fn flags_a_github_token() {
        let line = format!("token: gh{}p_{}", "", "a".repeat(36));
        assert!(looks_like_secret(&line));
    }

    #[test]
    fn leaves_ordinary_code_alone() {
        assert!(!looks_like_secret("let key = std::env::var(\"AWS_ACCESS_KEY_ID\")?;"));
        assert!(!looks_like_secret("// a short ghp_ mention is not a token"));
    }
}
