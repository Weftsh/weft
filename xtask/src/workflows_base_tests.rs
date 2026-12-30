//! The two workflows that compare a pull request with its base, their own steps run in a repository, and the check that
//! holds every other one to the same.

use super::super::jobs::jobs;
use super::*;
use crate::changelog::repo::Repo;
use crate::own_tree::file;
use crate::test_programs::program;

fn workflow(name: &str) -> String {
    std::fs::read_to_string(file(&format!(".github/workflows/{name}"))).unwrap()
}

/// A pull request merged into a `main` that went on after the base its event names, and what a job checks out of it.
struct Merged {
    repo: Repo,
    clone: Repo,
    /// What the event names.
    base: String,
    /// What it is merged into.
    main: String,
}

impl Merged {
    fn new(name: &str) -> Self {
        let repo = Repo::new(name);
        repo.branch("change", "main", &["The change"]);
        let base = repo.git(&["rev-parse", "main"]);
        repo.git(&["checkout", "-q", "main"]);
        repo.commit("Main goes on");
        let main = repo.git(&["rev-parse", "main"]);
        repo.merge("main", 1, "change");
        repo.git(&["config", "uploadpack.allowAnySHA1InWant", "true"]);
        repo.git(&["config", "uploadpack.allowFilter", "true"]);
        let clone = repo.shallow("main", "1");
        Self { repo, clone, base, main }
    }

    /// Runs the step `name` of the workflow `of` for an event whose workflow names `base`: what it left in the
    /// environment of the steps after it, and its outputs.
    fn runs(&self, of: &str, name: &str, event: &str, base: &str) -> (String, String) {
        let text = workflow(of);
        let named = text.split_once(&format!("- name: {name}\n")).expect(name).0.lines().count();
        let mut steps = jobs(&text).into_iter().flat_map(|job| job.steps);
        let script = steps.find(|step| step.line == named).expect(name).run.unwrap();
        let [env, output] = ["env", "output"].map(|file| self.clone.dir.join(".git").join(file));
        for file in [&env, &output] {
            std::fs::write(file, "").unwrap();
        }
        let ran = program("bash")
            .args(["--noprofile", "--norc", "-eo", "pipefail", "-c", &script])
            .current_dir(&self.clone.dir)
            .envs([("GITHUB_ENV", &env), ("GITHUB_OUTPUT", &output)])
            .envs([("GITHUB_EVENT_NAME", event), ("BASE", base), ("NUMBER", "")])
            .env("GITHUB_SHA", self.repo.git(&["rev-parse", "main"]))
            .output()
            .unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        (std::fs::read_to_string(env).unwrap(), std::fs::read_to_string(output).unwrap())
    }
}

/// From the event's base, what `main` got meanwhile started legs that the change does not reach, one of them red (#2333).
#[test]
fn a_pull_request_is_planned_from_the_main_it_is_merged_into() {
    let merged = Merged::new("plan-base");
    let plan = |event, base| merged.runs("ci.yml", "Fetch the base commit", event, base);
    let from = |base: &str| (format!("BASE={base}\n"), format!("base={base}\n"));
    let (base, main) = (merged.base.as_str(), merged.main.as_str());
    assert_eq!(plan("pull_request", base), from(main));
    assert_eq!(merged.clone.git(&["cat-file", "-t", main]), "commit");
    // Whatever the event has: a push to the branch names the commit before it, an opened one nothing.
    assert_eq!(plan("pull_request", ""), from(main));
    // A push goes by the last commit that passed, and a run by hand has none.
    assert_eq!(plan("push", base), from(base));
    assert_eq!(plan("workflow_dispatch", ""), from("unknown"));
}

/// Or the change is told that it made the build slower, when `main` did.
#[test]
fn a_pull_requests_clean_build_is_held_to_the_main_it_is_merged_into() {
    let name = "Fetch the base, and ask whether it is signed off now";
    let merged = Merged::new("build-time-base");
    let held_to = |event, base| merged.runs("build-time.yml", name, event, base).0;
    let (base, main) = (merged.base.as_str(), merged.main.as_str());
    assert_eq!(held_to("pull_request", base), format!("BASE={main}\n"));
    let commits = merged.clone.git(&["log", "--format=%s", &format!("{main}..HEAD")]);
    assert_eq!(commits, "Merge pull request #1 from Weftsh/change\nThe change");
    for event in ["push", "workflow_dispatch"] {
        assert_eq!(held_to(event, base), format!("BASE={base}\n"), "{event}");
    }
    assert!(
        workflow("build-time.yml").contains(" BASE: ${{ inputs.base || "),
        "a base named by hand goes first"
    );
}

/// The lines of a workflow the check names.
fn refused(text: &str) -> Vec<usize> {
    let found = problems(text);
    assert!(found.iter().all(|(_, why)| why.contains("first parent of `HEAD`") && why.contains("`plan`")));
    found.into_iter().map(|(line, _)| line).collect()
}

/// Word for word, what ci.yml and build-time.yml had until #2333.
#[test]
fn refuses_the_base_as_the_two_workflows_took_it() {
    let ci = "env:\n  A: b\n  # The base.\n  BASE: ${{ github.event_name == 'pull_request' && github.event.pull_request.base.sha || github.event.before }}\n\njobs:\n";
    assert_eq!(refused(ci), [4]);
    let build = "    steps:\n      - name: Fetch\n        env:\n          BASE: ${{ inputs.base || github.event.pull_request.base.sha || github.event.before }}\n        run: |\n          git fetch origin \"$BASE\"\n";
    assert_eq!(refused(build), [4]);
}

#[test]
fn refuses_its_other_spellings() {
    for value in [
        "${{ github.event.pull_request['base'].sha }}",
        "${{ github.event.pull_request['base']['sha'] }}",
        "${{ github['event']['pull_request'].base['sha'] }}",
        "'${{ github.event.pull_request[''base''].sha }}'",
        "\"${{ github.event.pull_request.base.sha }}\"",
        "${{ github.event.pull_request[ 'base' ].sha }}",
        // GitHub reads a name in either case.
        "${{ github.event.Pull_Request.BASE.sha }}",
    ] {
        assert_eq!(refused(&format!("env:\n  A: b\n  BASE: {value}\n")), [3], "{value}");
        assert_eq!(refused(&format!("    steps:\n      - run: git diff {value}\n")), [2], "{value}");
        assert_eq!(refused(&format!("env: {{ A: b, BASE: {value} }}\n")), [1], "{value}");
    }
    for text in [
        "'env':\n  A: b\n  BASE: ${{ github.event.pull_request.base.sha }}\n",
        "env:\n  BASE: >-\n    ${{ github.event.pull_request\n    .base.sha }}\n",
        "- run: |\n    git fetch\n    jq -r .pull_request.base.sha \"$GITHUB_EVENT_PATH\"\n",
        "- run: |\n    git fetch\n    jq -r '.pull_request[\"base\"][\"sha\"]' \"$GITHUB_EVENT_PATH\"\n",
        "-   name: x\n    env:\n      BASE: ${{ github.event.pull_request.base.sha }}\n",
    ] {
        assert_eq!(refused(text), [3], "{text}");
    }
}

#[test]
fn passes_a_comment_a_group_and_what_is_no_env_and_no_run() {
    for text in [
        "env:\n  # Never github.event.pull_request.base.sha.\n  A: b # nor pull_request.base.sha\n",
        "- run: |\n    # Not pull_request.base.sha, which trails main.\n    git fetch\n",
        "concurrency:\n  group: x-${{ github.event.pull_request.base.sha }}\n  cancel-in-progress: true\n",
        "    env:\n      A: b\n    concurrency:\n      group: x-${{ github.event.pull_request.base.sha }}\n",
        "- run: git fetch\n  with:\n    ref: ${{ github.event.pull_request.base.sha }}\n",
        "env:\n  HEAD: ${{ github.event.pull_request.head.sha }}\n  REF: ${{ github.event.pull_request.base.ref }}\n",
    ] {
        assert_eq!(refused(text), Vec::<usize>::new(), "{text}");
    }
}

/// Through `shape`, as `cargo xtask check` asks: a workflow and an action of ours, each by its file and its line.
#[test]
fn names_the_file_and_the_line() {
    let root = crate::temp_folder::TempFolder::new("base-shape");
    let step = "      - run: git diff ${{ github.event.pull_request.base.sha }}\n        shell: bash\n";
    let workflow = format!("defaults:\n  run:\n    shell: bash\njobs:\n  a:\n    steps:\n{step}");
    let action = format!("runs:\n  using: composite\n  steps:\n{step}");
    for (file, text) in [("workflows/a.yml", workflow), ("actions/ours/action.yml", action)] {
        let path = root.join(".github").join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let mut said = super::super::shape(&root);
    said.retain(|said| said.contains("first parent of `HEAD`"));
    let said: Vec<_> = said.iter().filter_map(|said| said.split_once(": ")).map(|(at, _)| at).collect();
    assert_eq!(said, [".github/workflows/a.yml:7", ".github/actions/ours/action.yml:4"]);
}
