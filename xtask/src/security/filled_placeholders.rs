//! The Release workflow writes a release's version and Weft's public key into the two install scripts as it publishes
//! them, in place of `@WEFT_VERSION@` and `@WEFT_RELEASE_PUBLIC_KEY@`. A script published without its key installs
//! nothing (decision 0189), so a placeholder the workflow does not fill would stop every install of that release; and
//! one it fills that no script holds means a script no longer checks what the workflow thinks it does. Both or neither.

use std::collections::BTreeSet;
use std::path::Path;

const RELEASE: &str = ".github/workflows/release.yml";
const SCRIPTS: [&str; 2] = ["install/cli.sh", "install/self-host.sh"];

pub(super) fn shape(root: &Path) -> Vec<String> {
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_default();
    let release = read(RELEASE);
    SCRIPTS.iter().flat_map(|script| apart(script, &read(script), &release)).collect()
}

/// Where `script` and the workflow that publishes it do not agree on what is filled in.
fn apart(script: &str, text: &str, release: &str) -> Vec<String> {
    let code = |text: &str| -> String {
        text.lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .flat_map(|line| [line, "\n"])
            .collect()
    };
    let (text, release) = (code(text), code(release));
    let (asks, fills) = (placeholders(&text, "@"), placeholders(&release, "s/@"));
    let mut problems = Vec::new();
    if !release.contains(&format!("sed \"$fill\" {script} > dist/")) {
        problems
            .push(format!("{RELEASE}: does not publish {script} through `sed \"$fill\"` (decision 0189)"));
    }
    problems.extend(asks.difference(&fills).map(|name| {
        format!("{script}: @{name}@ is filled by nothing in {RELEASE}, so the published script would refuse to run")
    }));
    problems.extend(
        fills
            .difference(&asks)
            .map(|name| format!("{RELEASE}: fills @{name}@, which {script} does not hold")),
    );
    problems
}

/// Every `@WEFT_...@` in `text` whose first `@` ends `before`.
fn placeholders<'a>(text: &'a str, before: &str) -> BTreeSet<&'a str> {
    text.match_indices(before)
        .filter_map(|(at, _)| Some(text.get(at + before.len()..)?.split_once('@')?.0))
        .filter(|name| name.starts_with("WEFT_") && name.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = "came_with=\"@WEFT_VERSION@\"\nkey=\"${WEFT_RELEASE_PUBLIC_KEY:-@WEFT_RELEASE_PUBLIC_KEY@}\"\n\
                          case \"$key\" in @*) ;; esac\n";
    const FILLED: &str = "          fill=\"s/@WEFT_VERSION@/$VERSION/; s/@WEFT_RELEASE_PUBLIC_KEY@/$KEY/\"\n\
                                    sed \"$fill\" install/cli.sh > dist/install.sh\n";

    #[test]
    fn refuses_a_script_and_a_workflow_that_do_not_fill_the_same_placeholders() {
        // The workflow's two lines as they were before the scripts held a key.
        let before = "          sed \"s/@WEFT_VERSION@/$VERSION/\" install/cli.sh > dist/install.sh\n";
        let found = apart("install/cli.sh", SCRIPT, before);
        assert!(
            found.iter().any(|p| p.contains("@WEFT_RELEASE_PUBLIC_KEY@ is filled by nothing")),
            "{found:?}"
        );
        let found = apart("install/cli.sh", "came_with=\"@WEFT_VERSION@\"\n", FILLED);
        assert!(found.iter().any(|p| p.contains("which install/cli.sh does not hold")), "{found:?}");
        let commented = FILLED.replace("fill=", "# fill=");
        assert_eq!(apart("install/cli.sh", SCRIPT, &commented).len(), 2, "a comment fills nothing");
        assert_eq!(apart("install/self-host.sh", SCRIPT, FILLED).len(), 1, "a script it does not publish");
    }

    #[test]
    fn takes_a_script_whose_every_placeholder_the_workflow_fills() {
        assert_eq!(apart("install/cli.sh", SCRIPT, FILLED), Vec::<String>::new());
    }
}
