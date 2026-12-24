//! Which verdicts `tools/factory-check.sh` still counts after `main` was merged in, over real git histories. What git
//! can do to a merge beyond these is in `tools/factory/merge_history_test.py`: both ask the same function.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::factory_check_tests::{NOT_SOUND, Said, check, comment, file, refused, without_git};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
const QA_IS_OLDER: &str = "QA looked at an older commit, and the reviewer looked at an older commit";

/// A repository on GitHub with `main` and the pull request's branch, `change`, which is checked out.
struct History {
    name: &'static str,
    dir: PathBuf,
    /// The commit both verdicts name.
    tested: String,
}

impl Drop for History {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Twenty lines, and what comes after them.
fn lines(last: &str) -> String {
    (0..20).map(|n| format!("line {n}\n")).chain([last.to_owned()]).collect()
}

impl History {
    fn new(name: &'static str) -> Self {
        let dir = std::env::temp_dir().join(format!("xtask-history-{}-{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("github")).unwrap();
        let mut history = Self { name, dir, tested: String::new() };
        history.git(&["init", "-q", "-b", "main"]);
        history.git(&["config", "uploadpack.allowFilter", "true"]);
        let start = lines("");
        history.commit(&[("a.rs", &start), ("b.rs", &start), ("CHANGELOG.md", &start)]);
        history.git(&["checkout", "-q", "-b", "change"]);
        history.tested = history.commit(&[("a.rs", &format!("ours\n{start}"))]);
        history
    }

    fn run(&self, args: &[&str]) -> (bool, String) {
        let mut git = Command::new("git");
        without_git(&mut git).args(["-c", "user.name=x", "-c", "user.email=x@example.com"]);
        let ran = git.args(args).current_dir(self.dir.join("github")).output().unwrap();
        (ran.status.success(), String::from_utf8(ran.stdout).unwrap().trim().to_owned())
    }

    fn git(&self, args: &[&str]) -> String {
        let (ok, printed) = self.run(args);
        assert!(ok, "git {args:?}: {printed}");
        printed
    }

    fn commit(&self, files: &[(&str, &str)]) -> String {
        for (name, text) in files {
            std::fs::write(self.dir.join("github").join(name), text).unwrap();
        }
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// A commit on another branch, made from `main` when it is not there yet. `change` is checked out again.
    fn on(&self, branch: &str, files: &[(&str, &str)]) -> String {
        if !self.run(&["checkout", "-q", branch]).0 {
            self.git(&["checkout", "-q", "-b", branch, "main"]);
        }
        let commit = self.commit(files);
        self.git(&["checkout", "-q", "change"]);
        commit
    }

    /// Merges it into `change`, with these files as a hand left them.
    fn merge(&self, other: &str, by_hand: &[(&str, &str)]) -> String {
        self.run(&["merge", "-q", "--no-ff", "--no-commit", other]);
        self.commit(by_hand)
    }

    /// The checkout the workflow makes: the newest commit alone, without the contents of files, and the script's own.
    fn checkout(&self) -> PathBuf {
        let here = self.dir.join("here");
        let _ = std::fs::remove_dir_all(&here);
        let there = format!("file://{}", self.dir.join("github").display());
        let clone =
            ["clone", "-q", "--depth=1", "--filter=blob:none", "--no-checkout", "-b", "change", &there];
        self.git(&[&clone[..], &[here.to_str().unwrap()]].concat());
        std::fs::create_dir_all(here.join("tools/factory")).unwrap();
        let script = "tools/factory/merge.py";
        std::fs::copy(Path::new(ROOT).join(script), here.join(script)).unwrap();
        here
    }

    /// The pull request as GitHub has it now, with both verdicts on the tested commit.
    fn said<'a>(&self, head: &'a str, checkout: &'a Path) -> Said<'a> {
        let changed = self.git(&["diff", "--name-only", "main...change"]);
        let files: Vec<String> = changed.lines().map(file).collect();
        Said {
            name: self.name,
            head,
            checkout: Some(checkout),
            comments: vec![
                comment("TEST VERDICT: PASS", &self.tested),
                comment("VERDICT: PASS", &self.tested),
            ],
            changed: files.len(),
            files,
            main: format!(r#"{{"sha": "{}"}}"#, self.git(&["rev-parse", "main"])),
            ..Said::default()
        }
    }

    fn holds(&self) {
        let (head, checkout) = (self.git(&["rev-parse", "change"]), self.checkout());
        let (printed, ok) = check(&self.said(&head, &checkout));
        assert!(ok, "{}: {printed}", self.name);
    }

    fn is_older(&self) {
        let (head, checkout) = (self.git(&["rev-parse", "change"]), self.checkout());
        refused(&self.said(&head, &checkout), QA_IS_OLDER);
    }
}

#[test]
fn a_verdict_counts_when_only_merges_of_main_came_after_it() {
    let history = History::new("merges");
    for n in 0..3 {
        history.on("main", &[("b.rs", &lines(&format!("main {n}\n")))]);
        history.merge("main", &[]);
        history.holds();
    }
}

#[test]
fn what_lies_more_than_eleven_merges_back_does_not_count() {
    let history = History::new("limit");
    for n in 0..11 {
        history.on("main", &[("b.rs", &lines(&format!("main {n}\n")))]);
        history.merge("main", &[]);
    }
    history.holds();
    history.on("main", &[("b.rs", "main\n")]);
    history.merge("main", &[]);
    history.is_older();
}

#[test]
fn a_data_migration_is_looked_at_again_after_a_merge_of_main() {
    let mut history = History::new("migration");
    std::fs::create_dir_all(history.dir.join("github/migrations")).unwrap();
    history.tested = history.commit(&[("migrations/0002.sql", "ours\n")]);
    history.holds();
    history.on("main", &[("b.rs", "main\n")]);
    history.merge("main", &[]);
    history.is_older();
}

#[test]
fn what_ci_makes_again_and_compares_may_be_settled_by_hand() {
    let mut history = History::new("compared");
    std::fs::create_dir_all(history.dir.join("github/skills/weft")).unwrap();
    std::fs::create_dir_all(history.dir.join("github/docs")).unwrap();
    let all = ["CHANGELOG.md", "skills/weft/reference.md", "docs/openapi.json"];
    history.tested = history.commit(&all.map(|name| (name, "ours\n")));
    history.on("main", &[("CHANGELOG.md", "main\n")]);
    history.merge("main", &all.map(|name| (name, "both\n")));
    history.holds();
}

#[test]
fn a_commit_of_its_own_makes_a_verdict_older_also_under_a_merge() {
    let history = History::new("own");
    history.commit(&[("b.rs", "more\n")]);
    history.is_older();
    history.on("main", &[("c.rs", "main\n")]);
    history.merge("main", &[]);
    history.is_older();
}

#[test]
fn a_merge_that_a_hand_changed_makes_a_verdict_older() {
    let history = History::new("by-hand");
    history.on("main", &[("b.rs", &lines("main\n"))]);
    history.merge("main", &[("b.rs", &lines("main\nmore\n"))]);
    history.is_older();
    let history = History::new("conflict");
    history.on("main", &[("a.rs", &format!("main\n{}", lines("")))]);
    history.merge("main", &[("a.rs", &format!("main\nours\n{}", lines("")))]);
    history.is_older();
}

#[test]
fn a_merge_of_anything_but_a_commit_main_has_been_at_makes_a_verdict_older() {
    let history = History::new("other");
    let half = history.on("other", &[("c.rs", "half\n")]);
    history.merge("other", &[]);
    history.is_older();
    // It reached `main` inside the other branch, and `main` itself was never at it.
    history.on("other", &[("c.rs", "whole\n")]);
    history.git(&["checkout", "-q", "main"]);
    history.merge("other", &[]);
    history.git(&["checkout", "-q", "-B", "change", &history.tested]);
    history.merge(&half, &[]);
    history.is_older();
}

#[test]
fn a_merge_of_three_or_one_the_other_way_round_makes_a_verdict_older() {
    let history = History::new("three");
    history.on("other", &[("c.rs", "other\n")]);
    history.on("main", &[("b.rs", "main\n")]);
    history.git(&["merge", "-q", "-m", "x", "main", "other"]);
    history.is_older();
    history.git(&["checkout", "-q", "-B", "change", "main"]);
    history.merge(&history.tested, &[]);
    history.is_older();
}

#[test]
fn a_history_that_was_written_again_makes_a_verdict_older() {
    let history = History::new("again");
    history.git(&["commit", "-q", "--amend", "-m", "y"]);
    history.is_older();
}

#[test]
fn the_newest_verdict_counts_and_a_block_on_an_earlier_commit_still_refuses() {
    let history = History::new("newest");
    let own = history.commit(&[("a.rs", "more\n")]);
    history.git(&["reset", "-q", "--hard", &history.tested]);
    history.on("main", &[("b.rs", "main\n")]);
    let (head, checkout) = (history.merge("main", &[]), history.checkout());
    let mut said = history.said(&head, &checkout);
    said.comments.push(comment("VERDICT: PASS", &own));
    refused(&said, "yet: the reviewer looked at an older commit");
    said.comments.push(comment("VERDICT: BLOCK", &history.tested));
    refused(&said, "yet: the reviewer found something to fix");
    said.comments.push(comment("VERDICT: PASS", &head));
    let (printed, ok) = check(&said);
    assert!(ok, "{printed}");
}

#[test]
fn sound_carries_over_with_its_verdict_and_is_asked_for_when_a_merge_brings_a_change_to_a_rule() {
    let history = History::new("sound");
    std::fs::create_dir_all(history.dir.join("github/xtask")).unwrap();
    history.git(&["checkout", "-q", "main"]);
    history.git(&["mv", "a.rs", "xtask/a.rs"]);
    history.commit(&[]);
    history.git(&["checkout", "-q", "change"]);
    let (head, checkout) = (history.merge("main", &[]), history.checkout());
    let mut said = history.said(&head, &checkout);
    assert_eq!(said.files, [file("xtask/a.rs")]);
    refused(&said, NOT_SOUND);
    let sound = |verdict: &str| {
        comment(verdict, &history.tested).replacen("`\"}", "`\\r\\n\\r\\nArchitecture: sound\"}", 1)
    };
    said.comments[0] = sound("TEST VERDICT: PASS");
    refused(&said, NOT_SOUND);
    said.comments[1] = sound("VERDICT: PASS");
    let (printed, ok) = check(&said);
    assert!(ok, "{printed}");
    said.comments.push(comment("VERDICT: PASS", &history.tested));
    refused(&said, NOT_SOUND);
}

#[test]
fn what_cannot_be_found_out_does_not_count_and_the_message_names_the_verdict() {
    let history = History::new("unknown");
    history.on("main", &[("b.rs", "main\n")]);
    let head = history.merge("main", &[]);
    history.holds();
    let checkout = history.checkout();
    let unanswered = Said { fails: ("/commits/main", "{}"), ..history.said(&head, &checkout) };
    refused(&unanswered, QA_IS_OLDER);
    let mut missing = history.said(&head, &checkout);
    missing.main = format!(r#"{{"sha": "{}"}}"#, "7".repeat(40));
    refused(&missing, QA_IS_OLDER);
    // The rest of the history is not to be had.
    std::fs::rename(history.dir.join("github"), history.dir.join("gone")).unwrap();
    let mut cut_short = missing;
    cut_short.main = format!(r#"{{"sha": "{head}"}}"#);
    refused(&cut_short, QA_IS_OLDER);
}
