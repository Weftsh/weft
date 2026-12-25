use super::*;

const WALL: (&str, &str) = ("docs/decisions/0014-preview-sign-in.md", "# 0014: Preview sign-in\n");
const MACS: (&str, &str) = ("docs/decisions/0216-linux-release-before-macos-cli.md", "# 0216: Linux first\n");

fn said(files: &[(&str, &str)]) -> Vec<String> {
    let texts: Vec<_> = files.iter().map(|(file, text)| ((*file).to_owned(), (*text).to_owned())).collect();
    problems(&texts, COUNTED)
}

/// What is said of decisions with these names, each headed by its own number, when `counted` was the last in a row.
fn said_of(names: &[&str], counted: u32) -> Vec<String> {
    let text = |name: &&str| {
        (format!("{FOLDER}{name}"), format!("# {}: A title\n", name.get(..4).unwrap_or_default()))
    };
    problems(&names.iter().map(text).collect::<Vec<_>>(), counted)
}

#[test]
fn refuses_a_number_two_decisions_took() {
    // As main had them on 22 December 2026.
    let told = ("docs/decisions/0216-what-an-app-is-told-of-a-request.md", "# 0216: What a build is told\n");
    let found = said(&[WALL, MACS, told]);
    let [problem] = found.as_slice() else { panic!("{found:?}") };
    assert!(problem.contains("0216 is 0216-linux-release-before-macos-cli.md's already"), "{problem}");
    assert!(problem.contains(RULE), "{problem}");
    assert!(said(&[WALL, MACS]).is_empty());
}

#[test]
fn refuses_the_next_number_in_the_row_before_two_have_it() {
    // As #579 and #581 had them on 23 December 2026, open at once, when main's last was 0249.
    for name in [
        "0250-weft-gives-up-its-ssh-key-once-the-agent-has-called.md",
        "0250-what-a-log-line-may-carry-out.md",
    ] {
        let found = said_of(&["0249-what-a-factory-run-used.md", name], 249);
        let [problem] = found.as_slice() else { panic!("{name}: {found:?}") };
        assert!(problem.contains(name) && problem.contains(RULE), "{problem}");
    }
    assert_eq!(said_of(&["0399-the-last-refused.md"], 249).len(), 1);
}

#[test]
fn takes_the_numbers_of_issues_and_pull_requests_and_those_counted_before() {
    let by_issue = [
        "0249-what-a-factory-run-used.md",
        "0400-the-first-taken.md",
        "0456-weft-gives-up-its-ssh-key.md",
        "0576-a-pull-request-without-an-issue.md",
        "0581-what-a-log-line-may-carry-out.md",
        "1028-a-number-of-four-digits.md",
    ];
    assert_eq!(said_of(&by_issue, 249), Vec::<String>::new());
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
