//! The version every binary says it is (decision 0060): the release's, set as `WEFT_VERSION` when the release
//! is built, or the workspace's own for any other build.

/// This build's version: `weft --version`, the agent's hello, the MCP server's, and the release a control plane
/// tells its servers to download unless told otherwise.
pub const VERSION: &str = match option_env!("WEFT_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// This build's version and the first 12 characters of the commit it was built from, when it was given one as
/// `WEFT_COMMIT`: `0.0.0+84464c4f0a1b`. Only ever said, to tie a line or an error to a change: what servers download is
/// named by [`VERSION`].
#[must_use]
pub fn release() -> String {
    release_of(VERSION, option_env!("WEFT_COMMIT"))
}

fn release_of(version: &str, commit: Option<&str>) -> String {
    match commit.filter(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_hexdigit())) {
        Some(commit) => format!("{version}+{}", commit.get(..12).unwrap_or(commit)),
        None => version.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{VERSION, release_of};
    use std::io::Write;
    use std::process::{Command, Stdio};

    const COMMIT: &str = "84464c4f0a1b2c3d4e5f60718293a4b5c6d7e8f9";

    #[test]
    fn says_a_version_made_of_numbers_and_dots() {
        let core = VERSION.split(['-', '+']).next().unwrap_or_default();
        assert_eq!(core.split('.').count(), 3, "{VERSION}");
        assert!(core.split('.').all(|part| part.parse::<u32>().is_ok()), "{VERSION}");
    }

    #[test]
    fn says_the_version_and_the_first_12_characters_of_the_commit() {
        assert_eq!(release_of("0.0.0", Some(COMMIT)), "0.0.0+84464c4f0a1b");
        assert_eq!(release_of("0.1.0-rc.1", Some("84464C4")), "0.1.0-rc.1+84464C4");
    }

    #[test]
    fn says_the_version_alone_without_a_commit_in_hexadecimal() {
        for none in
            [None, Some(""), Some("main"), Some("84464c4f0a1b-dirty"), Some(" 84464c4f0a1b"), Some("é")]
        {
            assert_eq!(release_of("0.0.0", none), "0.0.0", "{none:?}");
        }
    }

    /// What this file says when it is built with these set, as a workflow builds it: both are read as it is compiled,
    /// so a test in a build that was given neither shows nothing.
    fn built_with(version: Option<&str>, commit: &str) -> String {
        let program = std::env::temp_dir().join(format!("weft-version-{}", std::process::id()));
        let mut rustc = Command::new("rustc");
        rustc.args(["--edition", "2024", "--crate-name", "said", "-", "-o"]).arg(&program);
        rustc.env("CARGO_PKG_VERSION", "0.0.0").env_remove("WEFT_VERSION").env("WEFT_COMMIT", commit);
        if let Some(version) = version {
            rustc.env("WEFT_VERSION", version);
        }
        let mut rustc = rustc.stdin(Stdio::piped()).spawn().unwrap();
        let source = format!(
            "#[path = {:?}] mod version;\nfn main() {{ print!(\"{{}} {{}}\", version::VERSION, version::release()) }}",
            concat!(env!("CARGO_MANIFEST_DIR"), "/src/version.rs")
        );
        rustc.stdin.take().unwrap().write_all(source.as_bytes()).unwrap();
        assert!(rustc.wait().unwrap().success());
        let said = Command::new(&program).output().unwrap();
        std::fs::remove_file(&program).unwrap();
        String::from_utf8(said.stdout).unwrap()
    }

    /// Servers download the release `VERSION` names: with a commit in it there is none to download.
    #[test]
    fn a_commit_is_in_the_release_and_never_in_the_version() {
        assert_eq!(built_with(None, COMMIT), "0.0.0 0.0.0+84464c4f0a1b");
        assert_eq!(built_with(Some("0.1.13"), COMMIT), "0.1.13 0.1.13+84464c4f0a1b");
    }
}
