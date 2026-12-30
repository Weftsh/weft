//! The Release workflow's first job, its own steps run on a repository made up for each test.

use crate::changelog::repo::{CHANGELOG, Repo};
use crate::temp_folder::write_program;
use crate::test_programs::program;

/// The Release workflow's first job, from its checkout on, started on `main` for a commit of `repo` with 0.1.0 out,
/// `suite` what the walk suite came to on it and `unwalked` given as why nobody walked it: what it says, whether it lets
/// the release start, and the notes it made. `gh` stands in for GitHub's.
fn first_job(
    repo: &Repo,
    commit: &str,
    version: &str,
    rehearse: bool,
    suite: &str,
    unwalked: &str,
) -> (String, bool, String) {
    first_job_on("main", repo, &repo.git(&["rev-parse", commit]), version, rehearse, suite, unwalked)
}

/// The same started on `branch`, with `commit` given as it is.
fn first_job_on(
    branch: &str,
    repo: &Repo,
    commit: &str,
    version: &str,
    rehearse: bool,
    suite: &str,
    unwalked: &str,
) -> (String, bool, String) {
    let text = include_str!("../../.github/workflows/release.yml");
    let jobs = super::super::jobs(text);
    let job = jobs.iter().find(|job| job.name == "check").unwrap();
    let asks = |run: &&str| {
        ["changelog.sh", "release-", "git fetch", "walked.sh"].iter().any(|asked| run.contains(asked))
    };
    let steps: Vec<_> = job.steps.iter().filter_map(|step| step.run.as_deref()).filter(asks).collect();
    assert_eq!(steps.len(), 6, "{steps:?}");

    repo.git(&["config", "uploadpack.allowFilter", "true"]);
    repo.git(&["config", "uploadpack.allowAnySHA1InWant", "true"]);
    let clone = repo.shallow(branch, "1");
    clone.git(&["tag", "-d", "v0.1.0"]);
    // The suite's run is on the commit that is released.
    let runs = format!(
        "*/heavy.yml/runs?head_sha={commit}*) echo 7 ;; */heavy.yml/*) ;; */runs/7/jobs*) echo {suite} ;; */artifacts*) ;;"
    );
    let gh = format!("#!/bin/sh\ncase \"$*\" in {runs} *) echo v0.1.0 ;; esac\n");
    std::fs::create_dir(clone.dir.join("bin")).unwrap();
    write_program(&clone.dir.join("bin/gh"), &gh);
    let mut said = String::new();
    let (env, handed_on) = (clone.dir.join("env"), clone.dir.join("output"));
    for step in steps {
        if rehearse && (step.contains("changelog.sh check") || step.contains("release-walk.sh")) {
            continue;
        }
        let before = std::fs::read_to_string(&env).unwrap_or_default();
        let by = std::fs::read_to_string(&handed_on).unwrap_or_default();
        let ran = program("bash")
            .args(["-eo", "pipefail", "-c", &format!("PATH=$PWD/bin:$PATH\n{step}")])
            .current_dir(&clone.dir)
            .env("VERSION", version)
            .env("REHEARSE", rehearse.to_string())
            .env("UNWALKED", unwalked)
            .env("BEFORE", before.trim().trim_start_matches("BEFORE="))
            .env("GITHUB_REPOSITORY", "Weftsh/weft")
            .env("COMMIT", commit)
            .env("RELEASE_BRANCH", format!("release/v{version}"))
            .env("GITHUB_SHA", repo.git(&["rev-parse", branch]))
            .env("GITHUB_REF", format!("refs/heads/{branch}"))
            .env("GITHUB_ENV", &env)
            .env("GITHUB_OUTPUT", &handed_on)
            .env("GITHUB_STEP_SUMMARY", clone.dir.join("summary"))
            .env("WALKED_BY", by.lines().find_map(|line| line.strip_prefix("by=")).unwrap_or_default())
            .output()
            .unwrap();
        said.push_str(&String::from_utf8([ran.stdout, ran.stderr].concat()).unwrap());
        if !ran.status.success() {
            return (said, false, String::new());
        }
    }
    (said, true, std::fs::read_to_string(clone.dir.join("notes/NOTES.md")).unwrap())
}

#[test]
fn a_release_starts_only_with_every_note_in_its_section_and_a_rehearsal_lists_them() {
    let repo = Repo::new("first-job");
    for (number, branch) in [(1, "a"), (2, "b")] {
        repo.branch(branch, "v0.1.0", &[&format!("Changelog: What {branch} gives.")]);
        repo.merge("main", number, branch);
    }
    let (said, ok, notes) = first_job(&repo, "main", "0.0.0-rehearsal", true, "", "");
    assert!(ok, "{said}");
    assert!(notes.starts_with("\n- Waiting.\n"), "what still stands under Unreleased comes first: {notes}");
    assert!(
        notes.contains("- #1 Title of a\n  - What a gives.\n- #2 Title of b\n  - What b gives.\n"),
        "{notes}"
    );

    let release = |section: &str| {
        repo.write("CHANGELOG.md", &CHANGELOG.replace("- Waiting.", section));
        repo.commit("0.2.0's section");
        first_job(&repo, "main", "0.2.0", false, "", "a fix that cannot wait")
    };
    let (said, ok, _) = release("## 0.2.0 (2026-12-24)\n\n- One (#1).");
    assert!(!ok && said.contains("::error::the section of 0.2.0 in CHANGELOG.md leaves out #2"), "{said}");
    let (said, ok, notes) = release("## 0.2.0 (2026-12-24)\n\n- Both (#1, #2).");
    assert!(ok, "{said}");
    assert!(notes.starts_with("\n- Both (#1, #2).\n\n"), "{notes}");
}

/// What nobody walked goes out only with a reason, and its notes then hold it (decision 0237).
#[test]
fn a_release_of_what_nobody_walked_is_refused_or_its_notes_say_why() {
    let repo = Repo::new("unwalked");
    repo.write("web/a.ts", "a screen");
    repo.write("CHANGELOG.md", &CHANGELOG.replace("- Waiting.", "## 0.2.0 (2026-12-24)\n\n- A screen."));
    repo.commit("0.2.0's section");
    for blank in ["", "  ", " \n\t\r\n"] {
        let (said, ok, _) = first_job(&repo, "main", "0.2.0", false, "failure", blank);
        assert!(
            !ok && said.contains("::error::nobody has walked what this commit ships"),
            "{blank:?}: {said}"
        );
        assert!(said.contains("(none): web\n") && said.contains("tools/walk.sh record"), "{said}");
    }
    let (said, ok, notes) =
        first_job(&repo, "main", "0.2.0", false, "failure", "$(exit 1) cannot\n::error::wait");
    assert!(ok, "{said}");
    assert!(!said.contains("\n::error::"), "a line of its own is a command to the runner: {said}");
    let why = "**Released before it was walked by hand:** $(exit 1) cannot ::error::wait\n";
    assert_eq!(notes, format!("\n- A screen.\n\n\n{why}"));
    let (said, ok, notes) = first_job(&repo, "main", "0.0.0-rehearsal", true, "", "");
    assert!(ok && !notes.contains("walked"), "a rehearsal is not asked: {said}{notes}");
    // What the suite walked goes out with nothing committed, and a reason given all the same would not be true.
    for unwalked in ["", "nobody had the time"] {
        let (said, ok, notes) = first_job(&repo, "main", "0.2.0", false, "success", unwalked);
        assert!(ok && said.contains("the walk suite passed on this commit"), "{said}");
        assert_eq!(notes, "\n- A screen.\n\n");
    }
}

/// The commit is a release's, on a branch of its own, and `main`, which the run is on, has moved on (decision 0215).
#[test]
fn a_release_is_of_the_commit_it_was_given_and_only_the_runs_own_scripts_run() {
    let repo = Repo::new("given");
    repo.git(&["checkout", "-q", "-b", "release/v0.2.0"]);
    repo.write("CHANGELOG.md", &CHANGELOG.replace("- Waiting.", "## 0.2.0 (2026-12-24)\n\n- A screen."));
    repo.commit("0.2.0's section");
    repo.git(&["checkout", "-q", "-b", "changed"]);
    repo.write("tools/release-notes.sh", "echo it ran");
    repo.commit("A script");
    repo.branch("later", "main", &["Changelog: What later gives."]);
    repo.merge("main", 1, "later");

    let (said, ok, notes) = first_job(&repo, "release/v0.2.0", "0.2.0", false, "success", "");
    assert!(ok, "{said}");
    assert_eq!(notes, "\n- A screen.\n\n", "neither main's own notes nor its section: {said}");

    let changed = repo.git(&["rev-parse", "changed"]);
    for rehearse in [false, true] {
        let (said, ok, _) = first_job(&repo, "changed", "0.2.0", rehearse, "success", "");
        assert!(!ok && said.contains("::error::") && said.contains(": tools/release-notes.sh"), "{said}");
        assert!(!said.contains("it ran"), "{said}");
    }
    // On a work branch a rehearsal takes any commit, and there too it runs nothing of it.
    let (said, ok, notes) = first_job_on("later", &repo, &changed, "0.2.0", true, "", "");
    assert!(ok && !said.contains("it ran") && !notes.contains("it ran"), "{said}{notes}");

    // With no commit given a rehearsal is of the one it was started on, and a release is refused.
    let (said, ok, notes) = first_job_on("main", &repo, "", "0.0.0-rehearsal", true, "", "");
    assert!(ok && notes.contains("  - What later gives.\n"), "{said}{notes}");
    let (said, ok, _) = first_job_on("main", &repo, "", "0.2.0", false, "success", "");
    assert!(!ok && said.contains("full id"), "{said}");
}

/// A release's own branch was one to start it on until #452, with that branch's copy of the workflow.
#[test]
fn a_release_is_started_on_main_alone_and_a_rehearsal_anywhere() {
    let text = include_str!("../../.github/workflows/release.yml");
    let jobs = super::super::jobs(text);
    let check = jobs.iter().find(|job| job.name == "check").unwrap();
    let step =
        check.steps.iter().filter_map(|step| step.run.as_deref()).find(|run| run.contains("matching-refs"));
    for (on, starts) in
        [("main", true), ("release/v0.2.0", false), ("work", false), ("release/v0.2.0/main", false)]
    {
        let ran = program("bash")
            .args(["-eo", "pipefail", "-c", &format!("gh() {{ :; }}\n{}", step.unwrap())])
            .env("VERSION", "0.2.0")
            .env("GITHUB_REPOSITORY", "Weftsh/weft")
            .env("GITHUB_REF", format!("refs/heads/{on}"))
            .output()
            .unwrap();
        assert_eq!(ran.status.success(), starts, "{on}: {}", String::from_utf8_lossy(&ran.stdout));
    }
}
