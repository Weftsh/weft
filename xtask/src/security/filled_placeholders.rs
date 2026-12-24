//! The Release workflow writes a release's version and Weft's public key into the two install scripts as it publishes
//! them, in place of `@WEFT_VERSION@` and `@WEFT_RELEASE_PUBLIC_KEY@`. A script published without its key installs
//! nothing (decision 0189), so a placeholder the workflow does not fill would stop every install of that release; and
//! one it fills that no script holds means a script no longer checks what the workflow thinks it does. Both or neither.
//!
//! What both scripts hold is filled by the line `fill=`. What one of them holds alone, `@WEFT_VERSION_BEFORE@` in
//! `install.sh` (decision 0216), is filled on the line that publishes that script. Neither line does anything else: `sed`
//! could as well take the signature check out of a script that runs as root.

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
    let publishes = |line: &&str| line.contains(&format!("\" {script} > dist/"));
    let own: Vec<_> = release.lines().map(str::trim).filter(publishes).collect();
    let shared: Vec<_> = release.lines().map(str::trim).filter(|line| line.starts_with("fill=")).collect();
    let asks = placeholders(&text, "@");
    let fills: BTreeSet<_> = shared.iter().chain(&own).flat_map(|line| placeholders(line, "s/@")).collect();
    let mut problems = Vec::new();
    if own.is_empty() || !own.iter().all(|line| only_fills(line, script)) {
        problems.push(format!(
            "{RELEASE}: does not publish {script} through `sed \"$fill\"`, with nothing more than \
             `; s/@WEFT_<NAME>@/$<VALUE>/` after `$fill` (decision 0189)"
        ));
    }
    let substitutes = |line: &&str| {
        let commands = line.strip_prefix("fill=\"").and_then(|rest| rest.strip_suffix('"'));
        commands.is_some_and(|commands| commands.split("; ").all(is_substitution))
    };
    if !shared.iter().all(substitutes) {
        problems
            .push(format!("{RELEASE}: `fill=` does more than `s/@WEFT_<NAME>@/$<VALUE>/` (decision 0189)"));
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

/// Whether `line` is `sed "$fill" <script> > dist/<name>` and nothing else, but for more placeholders after `$fill`.
fn only_fills(line: &str, script: &str) -> bool {
    let parts = line
        .strip_prefix("sed \"$fill")
        .and_then(|rest| rest.split_once('"'))
        .and_then(|(more, rest)| Some((more, rest.strip_prefix(&format!(" {script} > dist/"))?)));
    parts.is_some_and(|(more, name)| {
        let mut commands = more.split("; ");
        commands.next() == Some("")
            && commands.all(is_substitution)
            && name.bytes().all(|b| b.is_ascii_lowercase() || b"-.".contains(&b))
    })
}

/// Whether a `sed` command puts one variable's value in the place of one placeholder: `s/@WEFT_<NAME>@/$<VALUE>/`, or
/// `${<VALUE>?}`.
fn is_substitution(command: &str) -> bool {
    let parts = command
        .strip_prefix("s/@")
        .and_then(|rest| rest.strip_suffix('/'))
        .and_then(|rest| rest.split_once("@/$"));
    parts.is_some_and(|(name, value)| {
        let value = value.strip_prefix('{').and_then(|v| v.strip_suffix("?}")).unwrap_or(value);
        name.starts_with("WEFT_") && is_name(name) && is_name(value)
    })
}

fn is_name(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
}

/// Every `@WEFT_...@` in `text` whose first `@` ends `before`.
fn placeholders<'a>(text: &'a str, before: &str) -> BTreeSet<&'a str> {
    text.match_indices(before)
        .filter_map(|(at, _)| Some(text.get(at + before.len()..)?.split_once('@')?.0))
        .filter(|name| name.starts_with("WEFT_") && is_name(name))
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

    /// `install.sh` alone names the release a Mac gets while its own has no Mac build (decision 0216).
    #[test]
    fn holds_what_one_script_alone_is_given_to_that_script_and_its_own_line() {
        let both = format!("{FILLED}          sed \"$fill\" install/self-host.sh > dist/self-host.sh\n");
        let names = format!("before=\"@WEFT_VERSION_BEFORE@\"\n{SCRIPT}");
        let given = both.replace(
            "\"$fill\" install/cli.sh",
            "\"$fill; s/@WEFT_VERSION_BEFORE@/$MAC_BEFORE/\" install/cli.sh",
        );
        assert_eq!(apart("install/cli.sh", &names, &given), Vec::<String>::new());
        assert_eq!(apart("install/self-host.sh", SCRIPT, &given), Vec::<String>::new());

        let one = |found: Vec<String>, says: &str| {
            assert!(found.len() == 1 && found[0].contains(says), "{says}: {found:?}");
        };
        one(apart("install/cli.sh", &names, &both), "@WEFT_VERSION_BEFORE@ is filled by nothing");
        one(apart("install/cli.sh", SCRIPT, &given), "which install/cli.sh does not hold");
        one(apart("install/self-host.sh", &names, &given), "@WEFT_VERSION_BEFORE@ is filled by nothing");
        let elsewhere = both.replace(
            "\"$fill\" install/self-host.sh",
            "\"$fill; s/@WEFT_VERSION_BEFORE@/$MAC_BEFORE/\" install/self-host.sh",
        );
        one(apart("install/self-host.sh", SCRIPT, &elsewhere), "which install/self-host.sh does not hold");
    }

    /// `sed` runs whatever it is given, so the lines may put values in the place of placeholders and do nothing else. The
    /// first line below published a `self-host.sh` that checks no signature, and passed.
    #[test]
    fn refuses_a_line_that_changes_a_script_in_any_other_way() {
        let line = "sed \"$fill\" install/self-host.sh > dist/self-host.sh";
        let both = format!("{FILLED}          {line}\n");
        assert_eq!(apart("install/self-host.sh", SCRIPT, &both), Vec::<String>::new());
        for other in [
            r#"sed "$fill; s/if ! openssl pkeyutl/if false \&\& openssl pkeyutl/" install/self-host.sh > dist/self-host.sh"#,
            r#"sed "$fill; /x/d" install/self-host.sh > dist/self-host.sh"#,
            r#"sed "$fill; s/@WEFT_VERSION@/$VERSION/; /x/d" install/self-host.sh > dist/self-host.sh"#,
            r#"sed "$fill; s/@WEFT_VERSION@/$VERSION/e" install/self-host.sh > dist/self-host.sh"#,
            r#"sed "$fill; s/@WEFT_VERSION@/$(id)/" install/self-host.sh > dist/self-host.sh"#,
            r#"sed "$fill; s/@WEFT_VERSION@/0.1.0/" install/self-host.sh > dist/self-host.sh"#,
            r#"sed "$fill" -e "/x/d" install/self-host.sh > dist/self-host.sh"#,
            r#"sed "$fill" install/self-host.sh > dist/self-host.sh; sed -i /x/d dist/self-host.sh"#,
            "sed \"$fill\" install/self-host.sh > dist/self-host.sh\nsed \"/x/d\" install/self-host.sh > dist/self-host.sh",
        ] {
            let found = apart("install/self-host.sh", SCRIPT, &both.replace(line, other));
            assert!(
                found.iter().any(|p| p.contains("does not publish install/self-host.sh")),
                "{other}: {found:?}"
            );
        }
        let shared = both.replace("/$KEY/", "/$KEY/; s/if ! openssl pkeyutl/if false/");
        let found = apart("install/self-host.sh", SCRIPT, &shared);
        assert!(found.len() == 1 && found[0].contains("`fill=` does more"), "{found:?}");
    }

    #[test]
    fn takes_a_script_whose_every_placeholder_the_workflow_fills() {
        assert_eq!(apart("install/cli.sh", SCRIPT, FILLED), Vec::<String>::new());
    }
}
