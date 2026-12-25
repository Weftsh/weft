use super::found_in;
use crate::test_programs::program;

fn refused(script: &str) -> usize {
    found_in("tools/a.sh", script).len()
}

/// `.github/workflows/factory.yml` at 1e93fff4, lines 60 to 68: two failed reads were equal, and passed for a revert.
const PASSED_FOR_A_REVERT: &str = r#"          if jq -e '.head.ref | startswith("claude/revert-")' "$said/pull.json" > /dev/null; then
            before=$(gh api "$repo/commits/main" --jq 'select(.parents | length == 2) | .parents[0].sha')
            if [ -n "$before" ]; then
              jq -n --arg head "$(gh api "$repo/commits/$commit" --jq .commit.tree.sha)" \
                --arg before "$(gh api "$repo/commits/$before" --jq .commit.tree.sha)" \
                '{head: $head, before: $before}' > "$said/revert.json"
            fi
          fi
"#;

#[test]
fn refuses_the_two_reads_that_passed_for_an_exact_revert() {
    let found = found_in(".github/workflows/factory.yml", PASSED_FOR_A_REVERT);
    assert_eq!(found.len(), 2, "{found:?}");
    for (problem, line) in found.iter().zip([4, 5]) {
        assert!(problem.starts_with(&format!(".github/workflows/factory.yml:{line}: ")), "{problem}");
        for said in
            ["`set -e` does not see it fail", "on a line of its own, `answer=$(gh ...)`", "\"$answer\""]
        {
            assert!(problem.contains(said), "{said}: {problem}");
        }
    }
}

/// The script that took their place (4b2523ee) asks by commands of their own, and names `$(gh ...)` in a comment.
#[test]
fn passes_the_script_that_took_their_place() {
    let script = include_str!("../../tools/factory-check.sh");
    assert!(script.contains("a `$(gh ...)` that fails inside another command"));
    assert_eq!(refused(script), 0);
}

#[test]
fn refuses_what_hides_the_failure() {
    for line in [
        // not-older.sh and release.yml at f88cedca.
        "case $(gh api \"repos/$R/compare/$live...$SHA\" 2> /dev/null | jq -r '.status // empty') in",
        "passed=$(for run in $(gh api \"repos/$R/runs?per_page=100\" --jq '.workflow_runs[].id'); do",
        "for run in $(gh api runs --jq '.[].id'); do echo \"$run\"; done",
        "local x=$(gh api a)",
        "export x=\"$(gh api a)\"",
        "readonly x=$(gh api a)",
        "declare -r x=$(gh api a)",
        "[ -n \"$(gh api a)\" ] || exit 1",
        "echo \"it says $(gh api a)\"",
        "gh api b -f title=$(gh api a)",
        "gh api b \\\n  -f \\\n  title=$(gh api a)",
        "jq --arg=\"$(gh api a)\" .",
        "GH_TOKEN=$(gh auth token) other",
        "x=$(gh api a)$(gh api b)",
        "x=\"$(gh api a) and more\"",
        "x=$(y=$(gh api a); echo \"$y\")",
        "x=\"${y:-$(gh api a)}\"",
        "$(gh api a)",
        "x=$( gh api a) other",
        "x=$(gh api a",
        "      - run: echo \"$(gh api a)\"",
        // Assignments, and `set -e` skips each: all but the last of a `&&` list, and what `!` turns round.
        "x=$(gh api a) && y",
        "x=\"$(gh api a)\" &&\n  y",
        "x=$(gh api a) \\\n  && y",
        "if x=$(gh api a) && y; then z; fi",
        "{ x=$(gh api a); } && y",
        "(x=$(gh api a)) && y",
        "! x=$(gh api a)",
        "y && ! x=$(gh api a)",
        // Of what an `if` or a `while` asks, only the last command decides.
        "if x=$(gh api a); y; then z; fi",
        "if ! x=$(gh api a); y; then z; fi",
        "while x=$(gh api a)\n  y; do z; done",
    ] {
        assert!(refused(line) > 0, "{line}");
    }
}

/// Each form the check allows because `set -e` stops there, or because the line itself looks at the failure, is run by
/// bash with a `gh` that fails: the list is held against bash, not against what we think of it.
#[test]
fn passes_the_assignments_that_bash_stops_at() {
    for line in [
        "x=$(gh api a)",
        "x+=\"$(gh api a)\"",
        "  x=\"$(gh release view \"v$V\" --json assets --jq '.assets[].name')\"",
        "x=$(gh api \"a/$(basename \"$b\")\" |\n  sed -n 's/.*(\"//p\n    s/a) b//p')\n",
        "[ -z \"$b\" ] || x=$(gh api a)",
        "if x=$(gh api a); then y=$(gh api b); else z=$(gh api c); fi",
        "if ! x=$(gh api a); then exit 1; fi",
        "if x=$(gh api a)\nthen y; else exit 1; fi",
        "until x=$(gh api a); do exit 1; done",
        "if x=$(gh api a) || exit 1; then y; fi",
        "y && x=$(gh api a)",
        "{ x=$(gh api a); } || exit 1",
        "case $b in\n  b) x=$(gh api a) ;;\nesac",
        "ask() { x=$(gh api a); }\nask",
        "(x=$(gh api a))",
        "echo \\\n  two\nx=$(gh api a) # and why",
        "x=$(gh api a) \\\n  || exit 1",
    ] {
        assert_eq!(refused(line), 0, "{line}");
        let script = format!("gh() {{ return 1; }}; y() {{ :; }}; b=b\n{line}\necho went on");
        let out = program("bash").args(["-eo", "pipefail", "-c", &script]).output().unwrap();
        let said = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
        assert!(!out.status.success() && !said.contains("went on"), "{line}: {said}");
        assert!(!said.contains("bash:"), "bash cannot read {line}: {said}");
    }
}

#[test]
fn passes_what_says_it_goes_on_and_what_does_not_ask() {
    for line in [
        "x=$(gh api a 2> /dev/null) || true",
        "x=$(gh api a |\n  jq -r '.runs[]\n    | select(.n > 1 and (.b == \"main\"))\n    | \"\\(.id) (\"')\n",
        "      - run: x=$(gh api a)",
        "# never `echo \"$(gh api a)\"` here",
        "x=$(ghost a) y=$(gh-pages b)",
        "gh api a > \"$(mktemp)\"",
    ] {
        assert_eq!(refused(line), 0, "{line}");
    }
}

/// What the step that asks for the heavy suites says, and whether it lets the release start, when GitHub answers each
/// question as `answers` (a shell `case`) does.
fn heavy_suites_passed(answers: &str) -> (String, bool) {
    let text = include_str!("../../.github/workflows/release.yml");
    let steps = super::super::steps(text);
    let step =
        steps.iter().filter_map(|step| step.run.as_deref()).find(|run| run.contains("$WAITS_ON")).unwrap();
    let gh = format!(
        "gh() {{ case \"$2\" in {answers} *) echo 'gh: Bad gateway (HTTP 502)' >&2; return 1;; esac; }}"
    );
    let out = program("bash")
        .args(["-eo", "pipefail", "-c", &format!("{gh}\n{step}")])
        .env("GITHUB_REPOSITORY", "Weftsh/weft")
        .env("COMMIT", "aaaaaaaa")
        .env("GITHUB_SHA", "bbbbbbbb")
        .env("GITHUB_REF_NAME", "main")
        .env("VERSION", "1.2.3")
        .env("WAITS_ON", "conformance-judge upgrade load")
        .output()
        .unwrap();
    let said = [out.stdout, out.stderr].map(|said| String::from_utf8(said).unwrap()).concat();
    (said, out.status.success())
}

/// "Not yet passed" sends a person to run the heavy suites again, an hour's work, for a question GitHub did not answer.
#[test]
fn a_release_stops_at_the_question_github_did_not_answer() {
    // The commit that is released, not main's newest, which is the run's own.
    let runs = "*/heavy.yml/runs?head_sha=aaaaaaaa*) printf '1\\n2\\n3\\n';;";
    let (one, two) = ("*/runs/1/jobs*) echo load;;", "*/runs/2/jobs*) printf 'upgrade\\nlint\\n';;");
    let three = "*/runs/3/jobs*) echo conformance-judge;;";
    let (said, ok) = heavy_suites_passed(&[runs, one, two, three].concat());
    assert!(ok, "in several runs: {said}");
    for (lost, answers) in [("the runs", vec![one]), ("the jobs of the first", vec![runs, two, three])] {
        let (said, ok) = heavy_suites_passed(&answers.concat());
        assert!(!ok && said.contains("HTTP 502") && !said.contains("not yet passed"), "{lost}: {said}");
    }
    for none in ["*/heavy.yml/runs*) ;;".to_owned(), [runs, one, two, "*/runs/3/jobs*) ;;"].concat()] {
        let (said, ok) = heavy_suites_passed(&none);
        assert!(
            !ok && said.contains("::error::not yet passed on aaaaaaaa:") && said.contains(" conformance"),
            "{said}"
        );
        assert!(said.contains(" -f ref=release/v1.2.3 "), "a branch that holds the commit: {said}");
    }
}

/// The walk's steps passed here once they had moved from heavy.yml into an action (#681).
#[test]
fn reads_the_steps_of_a_workflow_and_of_an_action_of_ours() {
    let root = std::env::temp_dir().join(format!("xtask-gh-answer-{}", std::process::id()));
    let step =
        "runs:\n  using: composite\n  steps:\n    - shell: bash\n      run: echo \"open: $(gh api pulls)\"\n";
    for file in [".github/workflows/heavy.yml", ".github/actions/walk/action.yml"] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, step).unwrap();
        let found = super::loses_githubs_answer(&root, &[file.to_owned()]);
        assert_eq!(found.len(), 1, "{file}: {found:?}");
        assert!(found[0].starts_with(&format!("{file}:5: ")), "{found:?}");
    }
    std::fs::remove_dir_all(&root).unwrap();
}
