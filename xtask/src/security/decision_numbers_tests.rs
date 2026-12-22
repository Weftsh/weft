use super::*;

const WALL: (&str, &str) = ("docs/decisions/0014-preview-sign-in.md", "# 0014: Preview sign-in\n");
const MACS: (&str, &str) = ("docs/decisions/0216-linux-release-before-macos-cli.md", "# 0216: Linux first\n");

fn said(files: &[(&str, &str)]) -> Vec<String> {
    let texts: Vec<_> = files.iter().map(|(file, text)| ((*file).to_owned(), (*text).to_owned())).collect();
    problems(&texts)
}

#[test]
fn refuses_a_number_two_decisions_took() {
    // As main had them on 22 December 2026.
    let told = ("docs/decisions/0216-what-an-app-is-told-of-a-request.md", "# 0216: What a build is told\n");
    let found = said(&[WALL, MACS, told]);
    let [problem] = found.as_slice() else { panic!("{found:?}") };
    assert!(problem.contains("0216 is 0216-linux-release-before-macos-cli.md's already"), "{problem}");
    assert!(said(&[WALL, MACS]).is_empty());
}

#[test]
fn refuses_a_decision_named_by_no_number_or_headed_by_another() {
    for name in ["216-short.md", "0216.md", "0216-.md", "0216_underscore.md", "notes.md", "0216-Capital.md"] {
        let file = format!("docs/decisions/{name}");
        assert_eq!(said(&[(&file, "# 0216: Linux first\n")]).len(), 1, "{name}");
    }
    assert_eq!(said(&[(MACS.0, "# 0215: Linux first\n")]).len(), 1, "renumbered by its name alone");
}

#[test]
fn refuses_what_cites_a_decision_that_is_not_there() {
    // Written as a word here, or the check would find these.
    for text in [
        "//! As decided (decision GONE).",
        "// Decision GONE says so",
        "decisions 0014, GONE and 0216",
        "decisions 0014 and\n/// GONE say so",
        "decision 0014 / GONE",
    ] {
        let found = said(&[WALL, MACS, ("bins/router/src/lib.rs", &text.replace("GONE", "9999"))]);
        let [problem] = found.as_slice() else { panic!("{text}: {found:?}") };
        assert!(problem.contains("9999, which docs/decisions/ does not have"), "{problem}");
    }
}

#[test]
fn takes_what_is_there_and_numbers_that_are_no_decision_s() {
    for text in [
        "(decision 0014), (decisions 0014, 0216).",
        "a decision of 2026, port 4700",
        "decision 0014. 2026 was the year",
        "decision 0014 (2026-12-21)",
        "umask 0217",
    ] {
        assert!(said(&[WALL, MACS, ("docs/guide.md", text)]).is_empty(), "{text}");
    }
}
