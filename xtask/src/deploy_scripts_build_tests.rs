//! `find-build.sh` and `not-older.sh` as deploy.yml runs them, with a `gh` that answers from files.

use std::path::PathBuf;
use std::process::{Command, Output};

use super::sandbox::{Sandbox, repo_root, temp_dir, write_executable};

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const NEWER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const KEPT: &str =
    r#"{"artifacts":[{"name":"web","expired":false},{"name":"control-plane","expired":false}]}"#;

/// GitHub, as a folder of answers: `gh api <path>` prints the file named by the path's last word before `?`.
struct GitHub(PathBuf);

impl GitHub {
    fn new(label: &str) -> Self {
        let dir = temp_dir(label);
        write_executable(
            &dir.join("bin/gh"),
            "#!/bin/bash\npath=${2%%\\?*}\nfile=\"$ANSWERS/$(tr / _ <<< \"${path#repos/Weftsh/weft/}\")\"\ncat \"$file\" 2>/dev/null || { echo '{\"status\":\"404\"}'; exit 1; }\n",
        );
        let answers = Self(dir);
        answers.says("commits/main", &format!(r#"{{"sha":"{SHA}"}}"#));
        answers.says("actions/runs/7/artifacts", KEPT);
        answers
    }

    fn says(&self, path: &str, json: &str) {
        std::fs::write(self.0.join(path.replace('/', "_")), json).expect("an answer");
    }

    /// The runs of a workflow on the commit, each an `(event, head branch, repository, status, conclusion)`.
    fn ran(&self, workflow: &str, runs: &[(&str, &str, &str, &str, &str)]) {
        let runs: Vec<String> = runs
            .iter()
            .map(|(event, branch, repository, status, conclusion)| {
                format!(
                    r#"{{"id":7,"head_sha":"{SHA}","event":"{event}","head_branch":"{branch}","head_repository":{{"full_name":"{repository}"}},"status":"{status}","conclusion":{conclusion}}}"#
                )
            })
            .collect();
        self.says(
            &format!("actions/workflows/{workflow}/runs"),
            &format!(r#"{{"workflow_runs":[{}]}}"#, runs.join(",")),
        );
    }

    fn run(&self, script: &str, args: &[&str], by_hand: bool) -> Output {
        let path = std::env::var("PATH").unwrap_or_default();
        Command::new("bash")
            .arg(repo_root().join(".github/deploy").join(script))
            .args(args)
            .env("PATH", format!("{}:{path}", self.0.join("bin").display()))
            .env("ANSWERS", &self.0)
            .env("GITHUB_REPOSITORY", "Weftsh/weft")
            .env("DEPLOY_SHA", SHA)
            .env("BY_HAND", by_hand.to_string())
            .env("FIND_BUILD_EVERY", "0")
            .env("FIND_BUILD_TRIES", "3")
            .output()
            .expect("bash")
    }

    fn find(&self) -> Output {
        self.run("find-build.sh", &[], false)
    }
}

impl Drop for GitHub {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn said(out: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

const PASSED: (&str, &str, &str, &str, &str) = ("push", "main", "Weftsh/weft", "completed", r#""success""#);

#[test]
fn ships_the_run_that_built_the_commit() {
    let github = GitHub::new("built");
    github.ran("deploy-build.yml", &[PASSED]);
    let out = github.find();
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "run=7\n");
}

/// A fork's branch can be called main, and a pull request from it runs what the fork wrote.
#[test]
fn never_ships_what_a_pull_request_built() {
    for theirs in [
        ("pull_request", "main", "stranger/weft", "completed", r#""success""#),
        ("push", "main", "stranger/weft", "completed", r#""success""#),
        ("push", "release/v1", "Weftsh/weft", "completed", r#""success""#),
    ] {
        let github = GitHub::new("fork");
        github.ran("deploy-build.yml", &[theirs]);
        let out = github.find();
        assert!(!out.status.success() && out.stdout.is_empty(), "{theirs:?}: {}", said(&out));
        // Nor does one vouch for a commit a person deploys by hand.
        github.ran("deploy-build.yml", &[PASSED]);
        github.ran("ci.yml", &[theirs]);
        let out = github.run("find-build.sh", &[], true);
        assert!(
            !out.status.success() && said(&out).contains("no run of CI on main that passed"),
            "{}",
            said(&out)
        );
    }
}

#[test]
fn deploys_by_hand_a_commit_ci_passed() {
    let github = GitHub::new("by-hand");
    github.ran("deploy-build.yml", &[PASSED]);
    github.ran("ci.yml", &[PASSED]);
    let out = github.run("find-build.sh", &[], true);
    assert!(out.status.success(), "{}", said(&out));
}

#[test]
fn leaves_a_build_a_newer_push_took_over_to_that_push() {
    let github = GitHub::new("cancelled");
    github.ran("deploy-build.yml", &[("push", "main", "Weftsh/weft", "completed", r#""cancelled""#)]);
    // Still main's newest commit: somebody cancelled it, and nothing else will deploy it.
    let out = github.find();
    assert!(!out.status.success() && said(&out).contains("Build it again"), "{}", said(&out));
    github.says("commits/main", &format!(r#"{{"sha":"{NEWER}"}}"#));
    let out = github.find();
    assert!(out.status.success() && out.stdout.is_empty(), "{}", said(&out));
}

#[test]
fn says_why_there_is_nothing_to_ship() {
    let github = GitHub::new("nothing");
    github.ran("deploy-build.yml", &[("push", "main", "Weftsh/weft", "completed", r#""failure""#)]);
    assert!(said(&github.find()).contains("ended in failure (run 7)"));
    github.ran("deploy-build.yml", &[("push", "main", "Weftsh/weft", "in_progress", "null")]);
    assert!(said(&github.find()).contains("no build of"));
    github.ran("deploy-build.yml", &[PASSED]);
    github.says("actions/runs/7/artifacts", r#"{"artifacts":[{"name":"web","expired":true}]}"#);
    let out = github.find();
    assert!(!out.status.success() && said(&out).contains("no longer keeps what it built"), "{}", said(&out));
}

/// A run of CI from last week, run again, passes again: its commit must not take this week's fixes off the server.
#[test]
fn refuses_to_deploy_a_commit_older_than_the_one_that_is_live() {
    let github = GitHub::new("older");
    let compared = format!("compare/{NEWER}...{SHA}");
    for (status, goes) in [("ahead", true), ("identical", true), ("behind", false), ("diverged", false)] {
        github.says(&compared, &format!(r#"{{"status":"{status}"}}"#));
        let out = github.run("not-older.sh", &[NEWER], false);
        assert_eq!(out.status.success(), goes, "{status}: {}", said(&out));
    }
    // A server that does not say, or that says a commit GitHub never had, is deployed to, as it always was.
    for unknown in ["", "oldcommit", "cccccccccccccccccccccccccccccccccccccccc"] {
        let out = github.run("not-older.sh", &[unknown], false);
        assert!(out.status.success(), "{unknown}: {}", said(&out));
    }
}

/// A link among the site's files would have Caddy serve what it leads to, and `install.sh`, root, copy through it.
#[test]
fn refuses_a_deploy_that_holds_a_link_before_touching_what_is_live() {
    let live = Sandbox::new("link");
    let repacked = Command::new("bash")
        .arg("-c")
        .arg(
            "set -e; mkdir x; tar -C x -xzf deploy.tgz; ln -s index.html x/site/secrets; tar -C x -czf deploy.tgz .; \
             rm -r x; sha256sum deploy.tgz > deploy.tgz.sha256",
        )
        .current_dir(&live.stage)
        .status()
        .expect("bash");
    assert!(repacked.success());
    let out = live.run_install("http://127.0.0.1:1/healthz", "deadbeef");
    assert!(
        !out.status.success() && said(&out).contains("neither a file nor a folder: site/secrets"),
        "{}",
        said(&out)
    );
    assert_eq!(std::fs::read_to_string(live.site.join("index.html")).expect("site"), "old-site");
}
