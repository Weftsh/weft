//! `tools/factory-check.sh`, the check a merge waits for (decision 0242), over what GitHub says of a pull request.

use std::path::Path;
use std::process::Command;

const NEW: &str = "1111111111111111111111111111111111111111";
const OLD: &str = "2222222222222222222222222222222222222222";
const PUSHED: &str = "2026-12-22T18:00:00Z";

/// What GitHub says of one pull request, each part as its API writes it.
struct Said<'a> {
    name: &'a str,
    branch: &'a str,
    labels: &'a [&'a str],
    comments: Vec<String>,
    events: Vec<String>,
    revert: &'a str,
}

impl Default for Said<'_> {
    fn default() -> Self {
        Self {
            name: "",
            branch: "claude/a-change",
            labels: &["review-pass"],
            comments: vec![comment("TEST VERDICT: PASS", NEW), comment("VERDICT: PASS", NEW)],
            events: Vec::new(),
            revert: "null",
        }
    }
}

/// A verdict as an agent posts it, about `commit`.
fn comment(verdict: &str, commit: &str) -> String {
    written(verdict, commit, "MEMBER", r#"{"slug": "claude"}"#)
}

fn written(verdict: &str, commit: &str, association: &str, app: &str) -> String {
    format!(
        r#"{{"author_association": "{association}", "performed_via_github_app": {app}, "body": "{verdict}\r\n\r\nCommit `{commit}`"}}"#
    )
}

fn approval(at: &str, app: &str) -> String {
    format!(
        r#"{{"event": "labeled", "label": {{"name": "lundin-ok"}}, "created_at": "{at}", "performed_via_github_app": {app}}}"#
    )
}

/// What the check prints, and whether the pull request may merge.
fn check(said: &Said<'_>) -> (String, bool) {
    let dir = std::env::temp_dir().join(format!("xtask-factory-{}-{}", std::process::id(), said.name));
    std::fs::create_dir_all(&dir).unwrap();
    let labels: Vec<String> = said.labels.iter().map(|l| format!(r#"{{"name": "{l}"}}"#)).collect();
    let pull = format!(
        r#"{{"head": {{"sha": "{NEW}", "ref": "{}"}}, "labels": [{}]}}"#,
        said.branch,
        labels.join(",")
    );
    let suites = format!(
        r#"[{{"check_suites": [{{"created_at": "2026-12-22T18:05:00Z"}}, {{"created_at": "{PUSHED}"}}]}}]"#
    );
    for (file, text) in [
        ("pull.json", pull),
        ("comments.json", format!("[[{}]]", said.comments.join(","))),
        ("events.json", format!("[[], [{}]]", said.events.join(","))),
        ("suites.json", suites),
        ("revert.json", said.revert.to_owned()),
    ] {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/factory-check.sh");
    let ran = Command::new("sh").arg(script).arg(&dir).output().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(ran.stderr.is_empty(), "{}", String::from_utf8_lossy(&ran.stderr));
    (String::from_utf8_lossy(&ran.stdout).into_owned(), ran.status.success())
}

fn refused(said: &Said<'_>, why: &str) {
    let (printed, ok) = check(said);
    assert!(!ok && printed.contains(why), "{}: {printed}", said.name);
}

#[test]
fn what_qa_and_the_reviewer_passed_may_merge() {
    let (printed, ok) = check(&Said { name: "passed", ..Said::default() });
    assert!(ok, "{printed}");
}

#[test]
fn a_label_alone_does_not_merge_a_pull_request() {
    refused(
        &Said { name: "label-alone", comments: Vec::new(), ..Said::default() },
        "QA has not looked at it yet",
    );
    let one = vec![comment("TEST VERDICT: PASS", NEW)];
    refused(
        &Said { name: "one-of-two", comments: one, ..Said::default() },
        "the reviewer has not looked at it yet",
    );
    refused(
        &Said { name: "no-label", labels: &["needs-review"], ..Said::default() },
        "no review-pass label yet",
    );
}

#[test]
fn a_verdict_on_an_older_commit_or_one_taken_back_does_not_count() {
    let stale = vec![comment("TEST VERDICT: PASS", OLD), comment("VERDICT: PASS", NEW)];
    refused(&Said { name: "stale", comments: stale, ..Said::default() }, "QA looked at an older commit");
    let mut again = Said::default().comments;
    again.push(comment("VERDICT: BLOCK", NEW));
    refused(
        &Said { name: "blocked", comments: again, ..Said::default() },
        "the reviewer found something to fix",
    );
}

#[test]
fn a_verdict_counts_only_from_an_agent_of_ours() {
    for (name, association, app) in [
        ("stranger", "NONE", r#"{"slug": "claude"}"#),
        ("by-hand", "MEMBER", "null"),
        ("app", "MEMBER", r#"{"slug": "x"}"#),
    ] {
        let comments =
            vec![comment("TEST VERDICT: PASS", NEW), written("VERDICT: PASS", NEW, association, app)];
        refused(&Said { name, comments, ..Said::default() }, "the reviewer has not looked at it yet");
    }
}

#[test]
fn what_waits_for_the_maintainer_merges_only_once_they_approved_the_newest_commit() {
    let waits = &["needs-lundin", "review-pass"];
    refused(&Said { name: "waits", labels: waits, ..Said::default() }, "waits for the maintainer");
    let labels = &["needs-lundin", "lundin-ok"];
    let events = vec![approval("2026-12-22T18:30:00Z", "null")];
    let (printed, ok) =
        check(&Said { name: "approved", labels, events, comments: Vec::new(), ..Said::default() });
    assert!(ok, "{printed}");
    let events = vec![approval("2026-12-22T17:30:00Z", "null")];
    refused(
        &Said { name: "before-the-push", labels, events, ..Said::default() },
        "older than the newest commit",
    );
    let events = vec![approval("2026-12-22T18:30:00Z", r#"{"slug": "claude"}"#)];
    refused(&Said { name: "by-an-agent", labels, events, ..Said::default() }, "only the maintainer may");
}

#[test]
fn a_revert_merges_without_verdicts_only_when_it_undoes_the_newest_merge_exactly() {
    let clean = Said {
        name: "revert",
        branch: "claude/revert-7",
        comments: Vec::new(),
        revert: r#"{"head": "aa", "before": "aa"}"#,
        ..Said::default()
    };
    let (printed, ok) = check(&clean);
    assert!(ok, "{printed}");
    let more = r#"{"head": "ab", "before": "aa"}"#;
    refused(&Said { name: "revert-more", revert: more, ..clean }, "undo the newest merge and nothing else");
    let named = Said { name: "revert-name", branch: "claude/revert-7", ..Said::default() };
    refused(&named, "undo the newest merge and nothing else");
}
