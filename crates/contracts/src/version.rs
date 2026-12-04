//! The version every binary says it is (decision 0060): the release's, set as `WEFT_VERSION` when the release
//! is built, or the workspace's own for any other build.

/// This build's version: `weft --version`, the agent's hello, the MCP server's, and the release a control plane
/// tells its servers to download unless told otherwise.
pub const VERSION: &str = match option_env!("WEFT_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

#[cfg(test)]
mod tests {
    use super::VERSION;

    #[test]
    fn says_a_version_made_of_numbers_and_dots() {
        let core = VERSION.split(['-', '+']).next().unwrap_or_default();
        assert_eq!(core.split('.').count(), 3, "{VERSION}");
        assert!(core.split('.').all(|part| part.parse::<u32>().is_ok()), "{VERSION}");
    }
}
