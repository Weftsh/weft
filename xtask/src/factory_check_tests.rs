//! `tools/factory-check.sh`, the check a merge waits for (decision 0242), over what GitHub says of a pull request.

use std::path::Path;
use std::process::Command;

const NEW: &str = "1111111111111111111111111111111111111111";
const OLD: &str = "2222222222222222222222222222222222222222";

/// What GitHub says of one pull request, each part as its API writes it.
struct Said<'a> {
    name: &'a str,
    branch: &'a str,
    labels: &'a [&'a str],
    comments: Vec<String>,
    /// The files it changes, each as GitHub lists it.
    files: Vec<String>,
    /// How many of them there are, by the pull request itself.
    changed: usize,
    revert: &'a str,
}

impl Default for Said<'_> {
    fn default() -> Self {
        Self {
            name: "",
            branch: "claude/a-change",
            labels: &["review-pass"],
            comments: vec![comment("TEST VERDICT: PASS", NEW), comment("VERDICT: PASS", NEW)],
            files: vec![file("crates/domain/src/lib.rs")],
            changed: 1,
            revert: "null",
        }
    }
}

/// A verdict as an agent posts it, about `commit`.
fn comment(verdict: &str, commit: &str) -> String {
    written(verdict, commit, "teammate", r#"{"slug": "claude"}"#)
}

/// Every author is a `CONTRIBUTOR`, as a workflow's token sees a member whose membership is not public.
fn written(verdict: &str, commit: &str, login: &str, app: &str) -> String {
    format!(
        r#"{{"user": {{"login": "{login}"}}, "author_association": "CONTRIBUTOR", "performed_via_github_app": {app}, "body": "{verdict}\r\n\r\nCommit `{commit}`"}}"#
    )
}

/// A verdict whose text goes on after the commit.
fn saying(verdict: &str, more: &str) -> String {
    comment(verdict, NEW).replacen("`\"}", &format!("`\\r\\n\\r\\n{more}\"}}"), 1)
}

fn file(path: &str) -> String {
    format!(r#"{{"filename": "{path}", "status": "modified"}}"#)
}

/// What the check prints, and whether the pull request may merge.
fn check(said: &Said<'_>) -> (String, bool) {
    let dir = std::env::temp_dir().join(format!("xtask-factory-{}-{}", std::process::id(), said.name));
    std::fs::create_dir_all(&dir).unwrap();
    let labels: Vec<String> = said.labels.iter().map(|l| format!(r#"{{"name": "{l}"}}"#)).collect();
    let pull = format!(
        r#"{{"head": {{"sha": "{NEW}", "ref": "{}"}}, "changed_files": {}, "labels": [{}]}}"#,
        said.branch,
        said.changed,
        labels.join(",")
    );
    let people =
        r#"[{"login": "teammate", "permission": "write"}, {"login": "stranger", "permission": "read"}]"#;
    for (file, text) in [
        ("pull.json", pull),
        ("comments.json", format!("[[{}]]", said.comments.join(","))),
        ("files.json", format!("[[], [{}]]", said.files.join(","))),
        ("people.json", people.to_owned()),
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
    for (name, login, app) in [
        ("stranger", "stranger", r#"{"slug": "claude"}"#),
        ("nobody-asked-about", "unknown", r#"{"slug": "claude"}"#),
        ("by-hand", "teammate", "null"),
        ("app", "teammate", r#"{"slug": "x"}"#),
    ] {
        let comments = vec![comment("TEST VERDICT: PASS", NEW), written("VERDICT: PASS", NEW, login, app)];
        refused(&Said { name, comments, ..Said::default() }, "the reviewer has not looked at it yet");
    }
}

#[test]
fn nothing_waits_for_a_person_and_no_label_stands_in_for_a_verdict() {
    let labels = &["needs-lundin", "review-pass"];
    let (printed, ok) = check(&Said { name: "no-wait", labels, ..Said::default() });
    assert!(ok, "{printed}");
    let labels = &["lundin-ok", "review-pass"];
    refused(
        &Said { name: "no-approval", labels, comments: Vec::new(), ..Said::default() },
        "QA has not looked at it yet",
    );
    refused(
        &Said { name: "approval-alone", labels: &["lundin-ok"], ..Said::default() },
        "no review-pass label yet",
    );
}

const NOT_SOUND: &str = "the reviewer did not write `Architecture: sound`";

#[test]
fn a_change_to_the_rules_the_checks_or_the_pipeline_also_needs_the_reviewer_to_call_it_sound() {
    let qa = || comment("TEST VERDICT: PASS", NEW);
    for path in [
        "CLAUDE.md",
        "REVIEW.md",
        "architecture.json",
        "docs/working/rules.md",
        ".claude/agents/review.md",
        ".semgrep/secret-compared-with-eq.yml",
        ".unslop/clippy.toml",
        ".githooks/pre-push",
        "xtask/src/gates.rs",
        "web/eslint.config.mjs",
        ".github/workflows/ci.yml",
        "tools/factory-check.sh",
        "tools/lib/main-runs.sh",
    ] {
        let said = |name, reviewer| Said {
            name,
            comments: vec![qa(), reviewer],
            files: vec![file("README.md"), file(path)],
            changed: 2,
            ..Said::default()
        };
        refused(&said("unsaid", comment("VERDICT: PASS", NEW)), NOT_SOUND);
        refused(&said("unsound", saying("VERDICT: PASS", "Architecture: unsound")), NOT_SOUND);
        let (printed, ok) = check(&said("sound", saying("VERDICT: PASS", "Architecture: sound\\r\\nWhy.")));
        assert!(ok, "{path}: {printed}");
    }
}

#[test]
fn only_the_reviewers_newest_verdict_calls_a_change_sound() {
    let files = || vec![file("CLAUDE.md")];
    let sound = || saying("VERDICT: PASS", "Architecture: sound");
    let by_qa = vec![saying("TEST VERDICT: PASS", "Architecture: sound"), comment("VERDICT: PASS", NEW)];
    refused(&Said { name: "sound-by-qa", comments: by_qa, files: files(), ..Said::default() }, NOT_SOUND);
    let before = vec![comment("TEST VERDICT: PASS", NEW), sound(), comment("VERDICT: PASS", NEW)];
    refused(&Said { name: "sound-before", comments: before, files: files(), ..Said::default() }, NOT_SOUND);
    let both = saying("VERDICT: PASS", "Architecture: sound\\r\\nArchitecture: unsound");
    let both = vec![comment("TEST VERDICT: PASS", NEW), both];
    refused(&Said { name: "sound-and-not", comments: both, files: files(), ..Said::default() }, NOT_SOUND);
}

#[test]
fn a_rule_moved_away_or_a_list_that_is_cut_short_counts_as_a_changed_rule() {
    let moved =
        r#"{"filename": "docs/old.rs", "previous_filename": "xtask/src/gates.rs", "status": "renamed"}"#;
    refused(&Said { name: "moved-away", files: vec![moved.to_owned()], ..Said::default() }, NOT_SOUND);
    refused(&Said { name: "cut-short", changed: 3001, ..Said::default() }, NOT_SOUND);
}

#[test]
fn what_a_pull_request_only_adds_a_line_to_is_no_rule() {
    let files = vec![file("docs/working/known-fixes.md"), file(".github/cla-signatures.txt")];
    let (printed, ok) = check(&Said { name: "no-rule", files, changed: 2, ..Said::default() });
    assert!(ok, "{printed}");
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

#[test]
fn a_revert_of_a_change_to_the_database_needs_both_verdicts() {
    let said = |name, comments| Said {
        name,
        branch: "claude/revert-7",
        comments,
        files: vec![file("crates/adapters/postgres/migrations/0001_first.sql")],
        revert: r#"{"head": "aa", "before": "aa"}"#,
        ..Said::default()
    };
    refused(&said("revert-database", Vec::new()), "QA has not looked at it yet");
    let (printed, ok) = check(&said("revert-database-read", Said::default().comments));
    assert!(ok, "{printed}");
}
