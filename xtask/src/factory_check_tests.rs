//! `tools/factory-check.sh`, the check a merge waits for (decision 0242), over what GitHub says of a pull request.

use crate::test_programs::program;
use std::path::Path;
use std::process::Command;

pub(super) const NEW: &str = "1111111111111111111111111111111111111111";
const OLD: &str = "2222222222222222222222222222222222222222";

const BEFORE: &str = "3333333333333333333333333333333333333333";
const TREE: &str = "4444444444444444444444444444444444444444";
const OTHER_TREE: &str = "5555555555555555555555555555555555555555";
const MERGE: &str = r#"{"parents": [{"sha": "3333333333333333333333333333333333333333"}, {"sha": "6"}]}"#;

const MERGE_PY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/factory/merge.py");

/// Runs the script with a `gh` that answers each question from a file, and as the real one does when it fails: what
/// GitHub said on its output, and a 1. A function and not a program, which another test's fork could hold open.
const WITH_GH: &str = r#"
gh() {
  for asked; do :; done
  case ${asked%%\?*} in
    *$FAILS) printf %s "$PRINTS"; return 1 ;;
    */pulls/7) cat "$SAID/pull" ;;
    */issues/7/comments) cat "$SAID/comments" ;;
    */pulls/7/files) cat "$SAID/files" ;;
    */collaborators/teammate/permission) echo '{"permission": "write", "user": {"login": "teammate"}}' ;;
    */collaborators/stranger/permission) echo '{"permission": "read", "user": {"login": "stranger"}}' ;;
    */collaborators/*/permission) echo '{"permission": "none", "user": null}' ;;
    */commits/main) cat "$SAID/main" ;;
    */commits/1111111111111111111111111111111111111111) cat "$SAID/head" ;;
    */commits/3333333333333333333333333333333333333333) cat "$SAID/before" ;;
    *) echo "nobody expected $asked" >&2; return 1 ;;
  esac
}
. "$SCRIPT"
"#;

/// What GitHub says of one pull request, each part as its API writes it.
pub(super) struct Said<'a> {
    pub(super) name: &'a str,
    /// Its newest commit.
    pub(super) head: &'a str,
    /// Where the script runs. Without one it has `merge.py`, and there is no history to look at.
    pub(super) checkout: Option<&'a Path>,
    pub(super) branch: &'a str,
    pub(super) labels: &'a [&'a str],
    pub(super) comments: Vec<String>,
    /// The files it changes, each as GitHub lists it.
    pub(super) files: Vec<String>,
    /// How many of them there are, by the pull request itself.
    pub(super) changed: usize,
    /// The newest commit on `main`.
    pub(super) main: String,
    /// The tree of the pull request's newest commit, and the one `main` held before its newest merge.
    pub(super) trees: [&'a str; 2],
    /// The question GitHub does not answer, by how its address ends, and what it prints instead.
    pub(super) fails: (&'a str, &'a str),
}

impl Default for Said<'_> {
    fn default() -> Self {
        Self {
            name: "",
            head: NEW,
            checkout: None,
            branch: "claude/a-change",
            labels: &["review-pass"],
            comments: vec![comment("TEST VERDICT: PASS", NEW), comment("VERDICT: PASS", NEW)],
            files: vec![file("crates/domain/src/lib.rs")],
            changed: 1,
            main: MERGE.to_owned(),
            trees: [TREE, OTHER_TREE],
            fails: ("nothing", ""),
        }
    }
}

/// A verdict as an agent posts it, about `commit`.
pub(super) fn comment(verdict: &str, commit: &str) -> String {
    written(verdict, commit, "teammate", r#"{"slug": "claude"}"#)
}

/// Every author is a `CONTRIBUTOR`, as a workflow's token sees a member whose membership is not public.
fn written(verdict: &str, commit: &str, login: &str, app: &str) -> String {
    format!(
        r#"{{"user": {{"login": "{login}", "type": "User"}}, "author_association": "CONTRIBUTOR", "performed_via_github_app": {app}, "body": "{verdict}\r\n\r\nCommit `{commit}`"}}"#
    )
}

/// A verdict whose text goes on after the commit.
pub(super) fn saying(verdict: &str, more: &str) -> String {
    comment(verdict, NEW).replacen("`\"}", &format!("`\\r\\n\\r\\n{more}\"}}"), 1)
}

pub(super) fn file(path: &str) -> String {
    format!(r#"{{"filename": "{path}", "status": "modified"}}"#)
}

/// Neither this machine's settings for git nor the repository of a hook that runs the tests.
pub(super) fn without_git(command: &mut Command) -> &mut Command {
    for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(name);
    }
    command.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_SYSTEM", "/dev/null")
}

/// What the check prints, and whether the pull request may merge.
pub(super) fn check(said: &Said<'_>) -> (String, bool) {
    let dir = std::env::temp_dir().join(format!("xtask-factory-{}-{}", std::process::id(), said.name));
    std::fs::create_dir_all(dir.join("tools/factory")).unwrap();
    std::fs::copy(MERGE_PY, dir.join("tools/factory/merge.py")).unwrap();
    let labels: Vec<String> = said.labels.iter().map(|l| format!(r#"{{"name": "{l}"}}"#)).collect();
    let pull = format!(
        r#"{{"head": {{"sha": "{}", "ref": "{}"}}, "changed_files": {}, "labels": [{}]}}"#,
        said.head,
        said.branch,
        said.changed,
        labels.join(",")
    );
    let commit = |tree: &str| format!(r#"{{"commit": {{"tree": {{"sha": "{tree}"}}}}}}"#);
    for (file, text) in [
        ("pull", pull),
        ("comments", format!("[[{}]]", said.comments.join(","))),
        ("files", format!("[[], [{}]]", said.files.join(","))),
        ("main", said.main.clone()),
        ("head", commit(said.trees[0])),
        ("before", commit(said.trees[1])),
    ] {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/factory-check.sh");
    let ran = without_git(program("sh").args(["-c", WITH_GH, "sh", "7"]))
        .arg(dir.join("answers"))
        .env("GITHUB_REPOSITORY", "x/y")
        .env("SCRIPT", script)
        .env("SAID", &dir)
        .env("FAILS", said.fails.0)
        .env("PRINTS", said.fails.1)
        .current_dir(said.checkout.unwrap_or(&dir))
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(ran.stderr.is_empty(), "{}", String::from_utf8_lossy(&ran.stderr));
    (String::from_utf8_lossy(&ran.stdout).into_owned(), ran.status.success())
}

pub(super) fn refused(said: &Said<'_>, why: &str) {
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

pub(super) const NOT_SOUND: &str = "the reviewer did not write `Architecture: sound`";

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
        ".config/nextest.toml",
        ".cargo/config.toml",
        "rust-toolchain.toml",
        "web/eslint.config.mjs",
        "web/dashboard/playwright.config.ts",
        ".github/workflows/ci.yml",
        "tools/factory-check.sh",
        "tools/lib/main-runs.sh",
        "tools/factory/claim.py",
        "tools/walk/walked.sh",
        "crates/application/src/billing.rs",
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
fn what_the_walk_goes_through_and_what_it_recorded_are_no_rule() {
    let files = vec![file("tools/walk/areas/shop.mjs"), file("tools/walk/recorded/shop.txt")];
    let (printed, ok) = check(&Said { name: "walked", files, changed: 2, ..Said::default() });
    assert!(ok, "{printed}");
}

/// A revert that nobody gave a verdict on, whose tree is what `main` held before its newest merge.
fn exact_revert(name: &str) -> Said<'_> {
    Said { name, branch: "claude/revert-7", comments: Vec::new(), trees: [TREE, TREE], ..Said::default() }
}

#[test]
fn a_revert_merges_without_verdicts_only_when_it_undoes_the_newest_merge_exactly() {
    let (printed, ok) = check(&exact_revert("revert"));
    assert!(ok, "{printed}");
    let more = Said { trees: [TREE, OTHER_TREE], ..exact_revert("revert-more") };
    refused(&more, "QA has not looked at it yet");
    let squash = format!(r#"{{"parents": [{{"sha": "{BEFORE}"}}]}}"#);
    refused(&Said { main: squash, ..exact_revert("revert-no-merge") }, "QA has not looked at it yet");
}

#[test]
fn a_revert_that_is_not_exact_merges_with_both_verdicts_like_any_other_change() {
    let passed = || Said::default().comments;
    let more = Said { trees: [TREE, OTHER_TREE], comments: passed(), ..exact_revert("revert-read") };
    let (printed, ok) = check(&more);
    assert!(ok, "{printed}");
    let rule = vec![file("CLAUDE.md")];
    refused(&Said { name: "revert-rule", files: rule, ..more }, NOT_SOUND);
}

#[test]
fn a_question_github_does_not_answer_never_lets_a_pull_request_in() {
    let limited = r#"{"message": "API rate limit exceeded", "status": "403"}"#;
    let pull = ["/pulls/7", "/comments", "/files", "/permission"];
    let revert = ["/pulls/7", "/comments", "/files", "/commits/main", NEW, BEFORE, "/commits/*"];
    for prints in ["", limited] {
        for asked in pull {
            let (printed, ok) = check(&Said { name: "no-answer", fails: (asked, prints), ..Said::default() });
            assert!(!ok, "{asked}: {printed}");
        }
        for asked in revert {
            let (printed, ok) = check(&Said { fails: (asked, prints), ..exact_revert("no-answer-revert") });
            assert!(!ok, "{asked}: {printed}");
        }
    }
}

#[test]
fn two_answers_that_are_no_commit_are_not_the_same_tree() {
    for tree in ["", "null", "Not Found"] {
        let said = Said { trees: [tree, tree], ..exact_revert("no-tree") };
        refused(&said, "QA has not looked at it yet");
    }
}

#[test]
fn a_revert_of_a_change_to_the_database_needs_both_verdicts() {
    let database = || vec![file("crates/adapters/postgres/migrations/0001_first.sql")];
    refused(&Said { files: database(), ..exact_revert("revert-database") }, "QA has not looked at it yet");
    let comments = Said::default().comments;
    let (printed, ok) = check(&Said { files: database(), comments, ..exact_revert("revert-database-read") });
    assert!(ok, "{printed}");
}
