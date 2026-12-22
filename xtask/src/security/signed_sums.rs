//! A script that downloads a release's `SHA256SUMS` checks Weft's signature on it (decision 0189). Sums from the place
//! the archive came from say only that the download is whole; the signature says whose it is.

use std::path::Path;

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| scripts(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        if let Some(number) = trusts_sums_alone(&text) {
            problems.push(format!(
                "{file}:{number}: downloads SHA256SUMS and never checks Weft's signature on it: fetch SHA256SUMS.sig \
                 beside it and verify it with the release key, as `fetch_release` does (decision 0189)"
            ));
        }
    }
    problems
}

/// The scripts that reach a person's machine or a server: those in `install/`, and those the control plane writes.
fn scripts(file: &str) -> bool {
    (file.starts_with("install/") && file.ends_with(".sh"))
        || (file.starts_with("crates/application/src/install")
            && file.ends_with(".rs")
            && !file.ends_with("_tests.rs"))
}

/// The line that downloads the sums, in a script that never downloads their signature or never verifies one.
fn trusts_sums_alone(text: &str) -> Option<usize> {
    let downloads = |name: &str| text.lines().position(|line| line.contains("curl ") && line.contains(name));
    let sums = downloads("/SHA256SUMS\"")?;
    let checked = downloads("/SHA256SUMS.sig\"").is_some() && text.contains("pkeyutl -verify");
    (!checked).then_some(sums + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_downloads_install_sh_and_self_host_sh_once_trusted_by_sums_alone() {
        let cli = r#"curl -fsSL "$releases/v$version/$file" -o "$tmp/$file" || fail "no $file in $releases/v$version"
curl -fsSL "$releases/v$version/SHA256SUMS" -o "$tmp/SHA256SUMS" || fail "no SHA256SUMS in $releases/v$version"
expected="$(awk -v name="$file" '$2 == name || $2 == "*" name { print $1 }' "$tmp/SHA256SUMS")"
"#;
        assert_eq!(trusts_sums_alone(cli), Some(2));
        let fetched =
            format!("{cli}curl -fsSL \"$releases/v$version/SHA256SUMS.sig\" -o \"$tmp/SHA256SUMS.sig\"\n");
        assert_eq!(trusts_sums_alone(&fetched), Some(2), "a signature nothing verifies");
        let verified = format!("{fetched}openssl pkeyutl -verify -pubin -inkey \"$tmp/key.der\" -rawin\n");
        assert_eq!(trusts_sums_alone(&verified), None);
        assert_eq!(
            trusts_sums_alone("sha256sum -c SHA256SUMS\n"),
            None,
            "sums that came with the script's own files"
        );
    }

    #[test]
    fn reads_every_script_that_installs_a_release() {
        for file in ["install/cli.sh", "install/self-host.sh", "crates/application/src/install_release.rs"] {
            assert!(scripts(file), "{file}");
        }
        for file in ["tools/timed-test.sh", "crates/application/src/install_release_tests.rs"] {
            assert!(!scripts(file), "{file}");
        }
    }
}
