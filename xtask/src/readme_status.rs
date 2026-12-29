//! Static gate: the `> **Status:` line of README.md names no version, and ROADMAP.md names none anywhere. Nothing in a
//! release writes either, so a version there is wrong from the next release on: the README said "0.1.0, released" when
//! 0.1.11 was out (issue #233), and the roadmap still did many releases later (issue #2041).

use std::path::Path;

const README: &str = "README.md";
const ROADMAP: &str = "ROADMAP.md";
const STATUS: &str = "> **Status:";

pub(crate) fn shape(root: &Path) -> Vec<String> {
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_default();
    let mut problems = in_status(&read(README));
    problems.extend(in_roadmap(&read(ROADMAP)));
    problems
}

fn in_status(text: &str) -> Vec<String> {
    named(README, "the status", text, |line| line.starts_with(STATUS))
}

/// A link to a release's tag names its version, so it is refused too.
fn in_roadmap(text: &str) -> Vec<String> {
    named(ROADMAP, "the roadmap", text, |_| true)
}

/// Each line of `file` that `held` picks and that names a version.
fn named(file: &str, what: &str, text: &str, held: impl Fn(&str) -> bool) -> Vec<String> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| held(line))
        .filter_map(|(at, line)| {
            let version = version(line)?;
            Some(format!(
                "{file}:{}: {what} names version {version}, which no release keeps current; say it without one",
                at + 1
            ))
        })
        .collect()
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
            in_status("# Weft Deploy\n\n> **Status: 0.1.0, released.** The hosted Weft is live: the site\n");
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
                assert_eq!(in_status(&line).len(), 1, "{line}");
            }
        }
    }

    #[test]
    fn passes_the_status_as_it_is_and_versions_elsewhere() {
        let readme = std::fs::read_to_string(crate::own_tree::file(README)).unwrap();
        assert!(readme.lines().any(|line| line.starts_with(STATUS)), "README.md has no `{STATUS}` line");
        assert_eq!(in_status(&readme), Vec::<String>::new());
        for text in [
            "> **Status: released.** Live at [weft.sh](https://weft.sh).\n\nInstall 0.1.11 with `VERSION=v0.1.11`.",
            "> **Status: released.** Runs on Ubuntu 24.04, at 203.0.113.10.",
        ] {
            assert_eq!(in_status(text), Vec::<String>::new(), "{text}");
        }
    }

    /// The two lines of ROADMAP.md that still told of the first release after many more (issue #2041).
    #[test]
    fn refuses_the_roadmap_that_told_of_the_first_release() {
        let phase = "| 3. Hosted beta | Self-hosting | 30 days on staging with chaos runs passing | Built; 0.1.0 is released and the hosted Weft is live at [app.weft.sh](https://app.weft.sh) |";
        let left = "- **The first release**, [0.1.0](https://github.com/Weftsh/weft/releases/tag/v0.1.0), is out (19 December 2026).";
        let found = in_roadmap(&format!("# Roadmap\n\n{phase}\n\n## Left to do\n\n{left}\n"));
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].starts_with("ROADMAP.md:3: ") && found[0].contains("0.1.0"), "{found:?}");
        assert!(found[1].starts_with("ROADMAP.md:7: ") && found[1].contains("0.1.0"), "{found:?}");
    }

    #[test]
    fn refuses_a_version_anywhere_in_the_roadmap() {
        for text in [
            "# Roadmap at 0.1.35",
            "Built, and out since v0.2.0-rc.1.",
            "| 4. GA | Launch | (0.1.35) |",
            "- [the newest release](https://github.com/Weftsh/weft/releases/tag/v0.1.35)",
            "[newest]: https://github.com/Weftsh/weft/releases/tag/v0.1.35",
        ] {
            assert_eq!(in_roadmap(text).len(), 1, "{text}");
        }
    }

    #[test]
    fn passes_a_roadmap_that_names_decisions_issues_and_other_numbers() {
        let text = "Built ([0052](docs/decisions/0052-snapshots-of-frozen-apps.md)), on Ubuntu 26.04, under 2 s.\n\
                    - **gVisor** ([#145](https://github.com/Weftsh/weft/issues/145)), at 203.0.113.10.";
        assert_eq!(in_roadmap(text), Vec::<String>::new());
    }
}
