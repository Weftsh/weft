//! Static gate: the `> **Status:` line of README.md names no version. Nothing in a release writes that line, so a
//! version in it is wrong from the next release on: it said "0.1.0, released" when 0.1.11 was out (issue #233).

use std::path::Path;

const README: &str = "README.md";
const STATUS: &str = "> **Status:";

pub(crate) fn shape(root: &Path) -> Vec<String> {
    std::fs::read_to_string(root.join(README)).map(|text| problems(&text)).unwrap_or_default()
}

fn problems(text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (at, line) in text.lines().enumerate().filter(|(_, line)| line.starts_with(STATUS)) {
        if let Some(version) = version(line) {
            problems.push(format!(
                "{README}:{}: the status names version {version}, which no release keeps current; say it without one",
                at + 1
            ));
        }
    }
    problems
}

/// The first `N.N.N` in `line`, whatever is around it: a `v`, a `-rc.1`, a link. Four numbers are an address.
fn version(line: &str) -> Option<&str> {
    line.split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
        .map(|word| word.trim_matches('.').trim_start_matches(['v', 'V']))
        .find(|word| {
            let mut parts = word.split('.');
            parts.clone().count() == 3
                && parts.all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_the_status_that_named_a_release_long_past() {
        let found =
            problems("# Weft Deploy\n\n> **Status: 0.1.0, released.** The hosted Weft is live: the site\n");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("README.md:3: "), "{found:?}");
        assert!(found[0].contains("0.1.0"), "{found:?}");
    }

    #[test]
    fn refuses_a_version_however_it_is_written() {
        for version in ["0.1.11", "v0.1.11", "0.2.0-rc.1", "v10.20.30-beta", "[0.1.11](x)", "tag/v0.1.11"] {
            for line in
                [format!("> **Status: {version}, released.**"), format!("> **Status: at {version}.**")]
            {
                assert_eq!(problems(&line).len(), 1, "{line}");
            }
        }
    }

    #[test]
    fn passes_the_status_as_it_is_and_versions_elsewhere() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let readme = std::fs::read_to_string(root.join(README)).unwrap();
        assert!(readme.lines().any(|line| line.starts_with(STATUS)), "README.md has no `{STATUS}` line");
        assert_eq!(problems(&readme), Vec::<String>::new());
        for text in [
            "> **Status: released.** Live at [weft.sh](https://weft.sh).\n\nInstall 0.1.11 with `VERSION=v0.1.11`.",
            "> **Status: released.** Runs on Ubuntu 24.04, at 203.0.113.10.",
        ] {
            assert_eq!(problems(text), Vec::<String>::new(), "{text}");
        }
    }
}
