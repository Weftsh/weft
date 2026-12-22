//! `.github/agent-gate.sh` run as its workflow runs it, with a stand-in for `gh` that answers from a folder and writes
//! down what was posted.

use std::os::unix::fs::PermissionsExt;
use std::process::Output;

use serde_json::{Value, json};

use super::{Command, EARLIER, HEAD, PathBuf, review, root, walk};

const REPO: &str = "repos/weft/try";
const TIP: &str = "7171717171717171717171717171717171717171";
const BEFORE: &str = "6262626262626262626262626262626262626262";

/// Answers with the file its path names (`+` for `/`), or with the one `after+` that path names once something was
/// posted; no file, no answer.
const GH: &str = r#"#!/usr/bin/env bash
at=${0%/*}
filter=.
words=
while [ $# -gt 0 ]; do
  case $1 in
    api | --paginate | --silent) ;;
    --jq) filter=$2; shift ;;
    -H) shift ;;
    -f) words+="${2#*=} | "; shift ;;
    *) path=$1 ;;
  esac
  shift
done
if [ -n "$words" ]; then echo "${path##*/} $words" >> "$at/posted"; exit 0; fi
path=${path//\//+}
if [ -e "$at/posted" ] && [ -e "$at/after+$path" ]; then path=after+$path; fi
[ -e "$at/$path" ] || { echo "no $path" >&2; exit 1; }
if [ "$filter" = . ]; then echo "$(<"$at/$path")"; else jq -r "$filter" "$at/$path"; fi
"#;

struct GitHub(PathBuf);

impl GitHub {
    /// A pull request by `shared`, who may push, as is `teammate`; `stranger` may not.
    fn new(name: &str, comments: &[(&str, &str)]) -> Self {
        let at = std::env::temp_dir().join(format!("weft-agent-gate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join("gh"), GH).unwrap();
        std::fs::set_permissions(at.join("gh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let hub = Self(at);
        hub.pull("shared", HEAD);
        hub.said("", comments);
        hub.has("pulls/7/reviews?per_page=100", &json!([]));
        hub.has("pulls/7/files?per_page=100", &json!([{"filename": "bins/cli/src/main.rs"}]));
        for (who, level) in [("shared", "admin"), ("teammate", "write"), ("stranger", "read")] {
            hub.has(&format!("collaborators/{who}/permission"), &json!({"permission": level}));
        }
        hub.has("git/ref/heads/main", &json!({"object": {"sha": TIP}}));
        hub.commit(HEAD, "a tree of its own", BEFORE);
        hub
    }

    fn write(&self, path: &str, text: &str) {
        std::fs::write(self.0.join(path.replace('/', "+")), text).unwrap();
    }

    fn has(&self, path: &str, answer: &Value) {
        self.write(&format!("{REPO}/{path}"), &answer.to_string());
    }

    fn pull(&self, author: &str, head: &str) {
        self.has(
            "pulls/7",
            &json!({
                "state": "open", "body": "**Built by:** Cy", "changed_files": 1, "user": {"login": author},
                "head": {"sha": head}, "base": {"ref": "main", "repo": {"default_branch": "main"}},
            }),
        );
    }

    /// The comments there are, or with `after/` those there are once the gate has said something.
    fn said(&self, when: &str, comments: &[(&str, &str)]) {
        let said: Vec<Value> = (0..)
            .zip(comments)
            .map(|(at, (who, text))| json!({"user": {"login": who}, "updated_at": format!("{at:03}"), "body": text}))
            .collect();
        self.write(&format!("{when}{REPO}/issues/7/comments?per_page=100"), &json!(said).to_string());
    }

    fn commit(&self, commit: &str, tree: &str, parent: &str) {
        self.has(
            &format!("git/commits/{commit}"),
            &json!({"tree": {"sha": tree}, "parents": [{"sha": parent}, {"sha": EARLIER}]}),
        );
    }

    fn diff(&self, commit: &str, text: &str) {
        self.write(&format!("{REPO}/compare/main...{commit}"), text);
    }

    fn run(&self, more: &[(&str, &str)]) -> Output {
        let path = format!("{}:{}", self.0.display(), std::env::var("PATH").unwrap_or_default());
        Command::new("bash")
            .arg(root().join(".github/agent-gate.sh"))
            .env("PATH", path)
            .envs([("REPO", "weft/try"), ("PR", "7"), ("RUN_URL", "https://run")])
            .env("GITHUB_OUTPUT", self.0.join("output"))
            .env_remove("GITHUB_STEP_SUMMARY")
            .envs(more.iter().copied())
            .output()
            .unwrap()
    }

    /// What it posted, a line for each: the commit, the status, the state, the note, the run.
    fn posts(&self, more: &[(&str, &str)]) -> Vec<String> {
        let out = self.run(more);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        self.posted()
    }

    fn posted(&self) -> Vec<String> {
        let posted = std::fs::read_to_string(self.0.join("posted")).unwrap_or_default();
        posted.lines().map(str::to_owned).collect()
    }
}

impl Drop for GitHub {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[track_caller]
fn one(posted: &[String], start: &str) {
    assert!(posted.len() == 1 && posted[0].starts_with(start), "{posted:?} is not one status {start:?}");
}

#[test]
fn says_it_on_the_newest_commit_for_whoever_may_push() {
    let hub = GitHub::new("passes", &[("shared", &review()), ("teammate", &walk())]);
    one(&hub.posts(&[]), &format!("{HEAD} agent-gate | success | Reviewed and run by hand"));
    let output = std::fs::read_to_string(hub.0.join("output")).unwrap();
    assert_eq!(output, format!("commit={HEAD}\nwaits=false\n"));
}

#[test]
fn takes_no_verdict_from_a_stranger_or_a_bot() {
    for (name, who) in [("stranger", "stranger"), ("bot", "helper[bot]"), ("nobody", "")] {
        let hub = GitHub::new(name, &[(who, &review()), (who, &walk())]);
        one(&hub.posts(&[]), &format!("{HEAD} agent-gate | pending | Needs a VERDICT"));
    }
}

#[test]
fn asks_whether_the_change_is_still_what_was_read() {
    let hunk = |at: &str, within: &str| {
        format!(
            "diff --git a/a.rs b/a.rs\nindex {at}aaaaaa..bbbbbbb 100644\n@@ -{at},3 +{at},4 @@ {within}\n+    Ok(())\n"
        )
    };
    let earlier = |text: String| text.replace(HEAD, EARLIER);
    let comments = [earlier(review()), earlier(walk())];
    let hub = GitHub::new("same", &[("shared", &comments[0]), ("shared", &comments[1])]);
    hub.diff(EARLIER, &hunk("10", "fn asks()"));
    // main was merged in, and its own lines moved the change's down.
    hub.diff(HEAD, &hunk("14", "fn asks()"));
    one(&hub.posts(&[]), &format!("{HEAD} agent-gate | success"));
    // The same lines in another place are another change; and so is one GitHub shows nothing of.
    let binary = "Binary files a/x and b/x differ\n";
    for (was, now) in [
        (hunk("10", "fn asks()"), hunk("14", "fn may_delete()")),
        (binary.to_owned(), binary.to_owned()),
        (String::new(), String::new()),
    ] {
        std::fs::remove_file(hub.0.join("posted")).unwrap();
        hub.diff(EARLIER, &was);
        hub.diff(HEAD, &now);
        one(&hub.posts(&[]), &format!("{HEAD} agent-gate | pending | The VERDICT is on another commit"));
    }
}

/// Two readings may cross, and the slower one had read before the BLOCK was there.
#[test]
fn what_is_said_while_it_reads_has_the_last_word() {
    let (review, walk) = (review(), walk());
    let hub = GitHub::new("crossed", &[("shared", &review), ("shared", &walk)]);
    let block = review.replace("PASS", "BLOCK");
    hub.said("after/", &[("shared", &review), ("shared", &walk), ("shared", &block)]);
    let posted = hub.posts(&[]);
    assert!(posted.last().unwrap().contains("| failure | The VERDICT by ada is BLOCK"), "{posted:?}");
}

#[test]
fn takes_an_earlier_success_back_when_github_does_not_answer() {
    let hub = GitHub::new("no-answer", &[("shared", &review()), ("teammate", &walk())]);
    std::fs::remove_file(hub.0.join("repos+weft+try+collaborators+teammate+permission")).unwrap();
    assert!(!hub.run(&[]).status.success());
    one(&hub.posted(), &format!("{HEAD} agent-gate | error"));
}

#[test]
fn keeps_the_maintainers_word_for_the_commit_he_was_asked_about() {
    let hub = GitHub::new("approved", &[("shared", &review()), ("shared", &walk())]);
    hub.pull("stranger", HEAD);
    let statuses = |creator: &str| json!([{"context": "agent-gate/maintainer", "state": "success", "creator": {"login": creator}}]);
    let given = format!("commits/{HEAD}/statuses?per_page=100");
    // Somebody else's status by that name is not his word.
    hub.has(&given, &statuses("shared"));
    one(&hub.posts(&[]), &format!("{HEAD} agent-gate | pending | Waits for the maintainer"));
    assert!(std::fs::read_to_string(hub.0.join("output")).unwrap().ends_with("waits=true\n"));

    // GitHub runs a job at once whose environment asks nobody: that approved nothing.
    let asked = [("APPROVED", HEAD), ("RUN", "9")];
    hub.has("actions/runs/9/approvals", &json!([]));
    std::fs::remove_file(hub.0.join("posted")).unwrap();
    one(&hub.posts(&asked), &format!("{HEAD} agent-gate | pending | The maintainer environment asks nobody"));

    let approved = json!([{
        "state": "approved", "user": {"login": "maintainer"}, "environments": [{"name": "maintainer"}],
    }]);
    hub.has("actions/runs/9/approvals", &approved);
    hub.has(&given, &statuses("github-actions[bot]"));
    std::fs::remove_file(hub.0.join("posted")).unwrap();
    let posted = hub.posts(&asked);
    assert!(posted[0].starts_with(&format!("{HEAD} agent-gate/maintainer | success")), "{posted:?}");
    assert!(posted[1].starts_with(&format!("{HEAD} agent-gate | success")), "{posted:?}");

    // Pushed to since he was asked: his word stays with the commit he saw.
    hub.pull("stranger", TIP);
    std::fs::remove_file(hub.0.join("posted")).unwrap();
    let posted = hub.posts(&asked);
    assert!(posted[0].starts_with(&format!("{HEAD} agent-gate/maintainer | success")), "{posted:?}");
    assert!(posted[1].starts_with(&format!("{TIP} agent-gate | pending")), "{posted:?}");
}

#[test]
fn a_whole_revert_of_mains_last_merge_waits_for_nobody() {
    let hub = GitHub::new("revert", &[]);
    hub.commit(HEAD, "as before", TIP);
    hub.commit(TIP, "broken", BEFORE);
    hub.commit(BEFORE, "as before", EARLIER);
    one(&hub.posts(&[]), &format!("{HEAD} agent-gate | success | Takes back main's last merge, whole"));
    for (tree, on) in [("as before, but for one file", TIP), ("as before", BEFORE)] {
        std::fs::remove_file(hub.0.join("posted")).unwrap();
        hub.commit(HEAD, tree, on);
        one(&hub.posts(&[]), &format!("{HEAD} agent-gate | pending | Needs a VERDICT"));
    }
}

/// It takes no runner CI waits for: no push and no pull request starts it, nor a clock.
#[test]
fn starts_on_a_comment_or_by_hand_and_on_nothing_else() {
    let workflow = std::fs::read_to_string(root().join(".github/workflows/agent-gate.yml")).unwrap();
    let on = workflow.split("\non:\n").nth(1).unwrap().split("\n\n").next().unwrap();
    let starts: Vec<&str> =
        on.lines().filter(|line| line.starts_with("  ") && !line.starts_with("   ")).collect();
    assert_eq!(starts, ["  issue_comment:", "  workflow_dispatch:"]);
}
