use super::release_problems;
use crate::changelog::repo::{CHANGELOG, Repo};

/// The shape release.yml must keep: Linux publish never waits on macos-latest (decision 0216).
const GOOD: &str = r#"
name: Release
run-name: "${{ inputs.rehearse && 'Rehearse' || 'Release' }} ${{ inputs.version }}"
concurrency:
  group: ${{ inputs.rehearse && format('rehearse-{0}', github.run_id) || format('release-{0}', inputs.version) }}
  cancel-in-progress: false
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - run: sh tools/lib/release-before.sh CHANGELOG.md $released
  build-linux:
    needs: check
    runs-on: ubuntu-latest
    steps:
      - run: true
  build-macos:
    needs: check
    runs-on: macos-latest
    env:
      TARGET: aarch64-apple-darwin
    steps:
      - run: true
  dashboard:
    needs: check
    runs-on: ubuntu-latest
    steps:
      - run: true
  pack:
    needs: [build-linux, dashboard]
    runs-on: ubuntu-latest
    steps:
      - run: true
  sign:
    needs: pack
    runs-on: ubuntu-latest
    steps:
      - run: true
  publish:
    needs: sign
    runs-on: ubuntu-latest
    steps:
      - run: true
  publish-macos:
    needs: [publish, build-macos]
    runs-on: ubuntu-latest
    steps:
      - run: true
  npm:
    needs: publish
    runs-on: ubuntu-latest
    steps:
      - run: true
"#;

#[test]
fn accepts_linux_publish_decoupled_from_macos() {
    assert_eq!(release_problems("release.yml", GOOD), Vec::new());
}

#[test]
fn ignores_other_workflows() {
    let broken = GOOD.replace("needs: sign", "needs: [sign, build-macos]");
    assert_eq!(release_problems("ci.yml", &broken), Vec::new());
}

#[test]
fn rejects_a_release_that_does_not_ask_for_the_one_before_it_first() {
    // v0.1.11's own first job, which released on a changelog of main's that had neither 0.1.10 nor 0.1.11.
    let text = GOOD.replace(
        "sh tools/lib/release-before.sh CHANGELOG.md $released",
        "sh tools/release-notes.sh \"$notes\" > /dev/null",
    );
    let found = release_problems("release.yml", &text);
    assert!(found.iter().any(|(_, p)| p.contains("release-before.sh")), "{found:?}");
    let text = GOOD.replacen("    needs: check\n", "", 1);
    let found = release_problems("release.yml", &text);
    assert!(found.iter().any(|(_, p)| p.contains("`build-linux` must need `check`")), "{found:?}");
}

#[test]
fn rejects_publish_that_needs_build_macos() {
    let text = GOOD.replace("needs: sign", "needs: [sign, build-macos]");
    let found = release_problems("release.yml", &text);
    assert!(found.iter().any(|(_, p)| p.contains("`publish` must not need `build-macos`")), "{found:?}");
}

#[test]
fn rejects_pack_that_needs_build_macos() {
    let text =
        GOOD.replace("needs: [build-linux, dashboard]", "needs: [build-linux, build-macos, dashboard]");
    let found = release_problems("release.yml", &text);
    assert!(found.iter().any(|(_, p)| p.contains("`pack` must not need `build-macos`")), "{found:?}");
}

#[test]
fn rejects_the_pre_0216_matrix_that_blocked_v0_1_10() {
    // Run 50930661479: one `build` job with macos-latest in the matrix; publish needed that job.
    let text = r#"
jobs:
  build:
    runs-on: ${{ matrix.os }}
    strategy:
      matrix:
        include:
          - os: ubuntu-latest
          - os: macos-latest
    steps:
      - run: true
  dashboard:
    runs-on: ubuntu-latest
    steps:
      - run: true
  publish:
    needs: [build, dashboard]
    runs-on: ubuntu-latest
    steps:
      - run: true
  npm:
    needs: publish
    runs-on: ubuntu-latest
    steps:
      - run: true
"#;
    let found = release_problems("release.yml", text);
    assert!(found.iter().any(|(_, p)| p.contains("build-macos")), "{found:?}");
    assert!(found.iter().any(|(_, p)| p.contains("publish-macos")), "{found:?}");
}

#[test]
fn rejects_npm_waiting_on_macos() {
    let text = GOOD.replace("  npm:\n    needs: publish\n", "  npm:\n    needs: [publish, publish-macos]\n");
    let found = release_problems("release.yml", &text);
    assert!(found.iter().any(|(_, p)| p.contains("`npm` must not wait on macOS")), "{found:?}");
}

#[test]
fn rejects_intel_mac_cli_builds() {
    let text = GOOD.replace(
        "TARGET: aarch64-apple-darwin",
        "TARGET: x86_64-apple-darwin\n      # also aarch64-apple-darwin so the positive check still passes",
    );
    let found = release_problems("release.yml", &text);
    assert!(found.iter().any(|(_, p)| p.contains("must not build x86_64-apple-darwin")), "{found:?}");
    // A negative guard line that only mentions the name is fine.
    let guard = format!("{GOOD}\n      - run: '! grep -F x86_64-apple-darwin dist/SHA256SUMS'\n");
    assert_eq!(release_problems("release.yml", &guard), Vec::new());
}

#[test]
fn rejects_a_release_whose_files_are_replaced_once_it_is_out() {
    // How the Mac build was first added: the sums every agent reads, deleted and uploaded again.
    let was = r#"
      - name: Attach the Apple Silicon CLI and the re-signed sums to the release
        if: ${{ !inputs.rehearse }}
        env:
          GH_TOKEN: ${{ github.token }}
        run: |
          # Archive first, then the sums that name it (decision 0216).
          gh release upload "v$VERSION" "dist/weft-cli-$VERSION-aarch64-apple-darwin.tar.gz" \
            --repo "$GITHUB_REPOSITORY" --clobber
          gh release upload "v$VERSION" dist/SHA256SUMS dist/SHA256SUMS.sig \
            --repo "$GITHUB_REPOSITORY" --clobber
"#;
    let found = release_problems("release.yml", &format!("{GOOD}{was}"));
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().all(|(_, p)| p.contains("under a name of its own")), "{found:?}");
    let deleted = "      - run: gh release delete-asset v1.2.3 SHA256SUMS --yes\n";
    assert_eq!(release_problems("mac.yml", deleted).len(), 1, "in any workflow");
    let added = was.replace(" --clobber", "");
    assert_eq!(release_problems("release.yml", &format!("{GOOD}{added}")), Vec::new());
}

/// The Release workflow's own step, run on a Mac build that stands in for one.
#[test]
fn signs_the_mac_build_with_sums_that_name_it_alone() {
    let why =
        "the step runs on a Linux runner alone, with bash 4's `${name,,}` and OpenSSL's `pkeyutl -rawin`";
    if crate::tools_lib::left_out_on_a_mac("release.yml's step that signs the Mac build", why) {
        return;
    }
    let text = include_str!("../../.github/workflows/release.yml");
    let jobs = super::super::jobs(text);
    let job = jobs.iter().find(|job| job.name == "publish-macos").unwrap();
    let signs = |run: &&str| run.contains("pkeyutl -sign");
    let step = job.steps.iter().filter_map(|step| step.run.as_deref()).find(signs).unwrap();

    let root = std::env::temp_dir().join(format!("xtask-mac-sums-{}", std::process::id()));
    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).unwrap();
    std::fs::write(dist.join("weft-cli-9.9.9-aarch64-apple-darwin.tar.gz"), "a Mac's build").unwrap();
    let bash = |script: &str, key: &str, public: &str| {
        let out = std::process::Command::new("bash")
            .args(["-eo", "pipefail", "-c", script])
            .current_dir(&dist)
            .env("VERSION", "9.9.9")
            .env("WEFT_RELEASE_SIGNING_KEY", key)
            .env("WEFT_RELEASE_PUBLIC_KEY", public)
            .output()
            .unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap())
    };
    let key = bash("openssl genpkey -algorithm ed25519", "", "").1;
    let public = "openssl pkey -pubout -outform DER <<< \"$WEFT_RELEASE_SIGNING_KEY\" | tail -c 32 | \
                  od -An -tx1 | tr -d ' \\n'";
    let public = bash(public, &key, "").1;
    assert!(!bash(step, "", &public).0, "a release with no key to sign with stops");
    assert!(!bash(step, &key, &"0".repeat(64)).0, "so does one whose agents were built with another key");
    let (signed, said) = bash(step, &key, &public);
    assert!(signed && said.contains("Verified Successfully"), "{said}");
    let names: Vec<_> = std::fs::read_to_string(dist.join("SHA256SUMS.macos"))
        .unwrap()
        .lines()
        .map(|line| line.split_once("  ").unwrap().1.to_owned())
        .collect();
    assert_eq!(names, ["weft-cli-9.9.9-aarch64-apple-darwin.tar.gz"]);
    assert!(!dist.join("SHA256SUMS").exists(), "what the agents read is not its business");
    std::fs::remove_dir_all(&root).unwrap();
}

/// What `cargo xtask check` says of the repository's own `file` once `from` in it is `to`.
fn changed(file: &str, from: &str, to: &str) -> Vec<(usize, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows");
    let text = std::fs::read_to_string(root.join(file)).expect(file);
    assert_eq!(release_problems(file, &text), Vec::new(), "{file} as it is");
    assert_eq!(text.matches(from).count(), 1, "{from} in {file}");
    release_problems(file, &text.replace(from, to))
}

/// Each change to the group that a `must-fail` config of `specs/tla/ReleaseRuns.tla` breaks.
#[test]
fn refuses_a_release_that_does_not_wait_for_the_run_of_its_version_alone() {
    let own = "${{ inputs.rehearse && format('rehearse-{0}', github.run_id) || format('release-{0}', inputs.version) }}";
    let block = format!("concurrency:\n  group: {own}\n  cancel-in-progress: false\n");
    for (from, to) in [
        // `ReleaseRunsMC.must-fail.cfg`: release.yml as it was, with no group.
        (block.as_str(), ""),
        (block.as_str(), "# concurrency:\n"),
        // `ReleaseRunsMC.must-fail-wide.cfg`: a release waits for another version's.
        (own, "release"),
        // `ReleaseRunsMC.must-fail-rehearsals.cfg`: a rehearsal waits, and is waited for.
        (own, "release-${{ inputs.version }}"),
    ] {
        let found = changed("release.yml", from, to);
        assert!(found.len() == 1 && found[0].1.contains("one run at a time"), "{to}: {found:?}");
    }
    // `ReleaseRunsMC.must-fail-cancels.cfg`, for the workflow, for one job of it, and by a condition.
    for (from, to) in [
        ("  cancel-in-progress: false\n", "  cancel-in-progress: true\n"),
        ("  cancel-in-progress: false\n", "  cancel-in-progress: ${{ !inputs.rehearse }}\n"),
        (
            "  publish:\n",
            "  publish:\n    concurrency:\n      group: publish\n      cancel-in-progress: true\n",
        ),
        ("  publish:\n", "  publish:\n    concurrency: { group: publish, cancel-in-progress: true }\n"),
    ] {
        let found = changed("release.yml", from, to);
        assert!(found.len() == 1 && found[0].1.contains("ends a run that is going"), "{to}: {found:?}");
    }
}

/// What the lists of runs said before: "Release", "Heavy suites" and "Deploy" on every line.
#[test]
fn refuses_a_run_whose_name_does_not_say_what_it_is_for() {
    for (file, named) in [
        (
            "release.yml",
            "run-name: \"${{ inputs.rehearse && 'Rehearse' || 'Release' }} ${{ inputs.version }}\"\n",
        ),
        ("heavy.yml", "run-name: \"Heavy suites: ${{ inputs.suites }}\"\n"),
        (
            "deploy.yml",
            "run-name: Deploy ${{ github.event_name == 'workflow_run' && github.event.workflow_run.head_sha || github.event.inputs.sha || github.sha }}\n",
        ),
    ] {
        for to in ["", "# run-name: soon\n", "run-name: A run\n"] {
            let found = changed(file, named, to);
            assert!(found.len() == 1 && found[0].1.contains("`run-name`"), "{file}, {to:?}: {found:?}");
        }
    }
    // The commit GitHub shows, which is main as it was when the run was made: run 51223929110.
    let found = changed(
        "deploy.yml",
        "run-name: Deploy ${{ github.event_name == 'workflow_run' && github.event.workflow_run.head_sha || github.event.inputs.sha || github.sha }}",
        "run-name: Deploy ${{ github.sha }}",
    );
    assert!(found.len() == 1 && found[0].1.contains("`run-name`"), "{found:?}");
}

/// The Release workflow's first job, from its changelog on, for a commit of `repo` with 0.1.0 out and `unwalked` given as
/// why nobody walked it: what it says, whether it lets the release start, and the notes it made. `gh` stands in for
/// GitHub's.
fn first_job(
    repo: &Repo,
    commit: &str,
    version: &str,
    rehearse: bool,
    unwalked: &str,
) -> (String, bool, String) {
    let text = include_str!("../../.github/workflows/release.yml");
    let jobs = super::super::jobs(text);
    let job = jobs.iter().find(|job| job.name == "check").unwrap();
    let asks = |run: &&str| {
        ["changelog.sh", "release-", "git fetch", "walked.sh"].iter().any(|asked| run.contains(asked))
    };
    let steps: Vec<_> = job.steps.iter().filter_map(|step| step.run.as_deref()).filter(asks).collect();
    assert_eq!(steps.len(), 5, "{steps:?}");

    let sha = repo.git(&["rev-parse", commit]);
    repo.git(&["branch", "-f", "released", commit]);
    repo.git(&["config", "uploadpack.allowFilter", "true"]);
    repo.git(&["config", "uploadpack.allowAnySHA1InWant", "true"]);
    let clone = repo.shallow("released", "1");
    clone.git(&["tag", "-d", "v0.1.0"]);
    clone.write("bin/gh", "#!/bin/sh\necho v0.1.0\n");
    let mut said = String::new();
    let env = clone.dir.join("env");
    for step in steps {
        if rehearse && (step.contains("changelog.sh check") || step.contains("walked.sh check")) {
            continue;
        }
        let before = std::fs::read_to_string(&env).unwrap_or_default();
        let ran = std::process::Command::new("bash")
            .args(["-eo", "pipefail", "-c", &format!("chmod +x bin/gh; PATH=$PWD/bin:$PATH\n{step}")])
            .current_dir(&clone.dir)
            .env("VERSION", version)
            .env("REHEARSE", rehearse.to_string())
            .env("UNWALKED", unwalked)
            .env("BEFORE", before.trim().trim_start_matches("BEFORE="))
            .env("GITHUB_REPOSITORY", "Weftsh/weft")
            .env("GITHUB_SHA", &sha)
            .env("GITHUB_ENV", &env)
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
    let (said, ok, notes) = first_job(&repo, "main", "0.0.0-rehearsal", true, "");
    assert!(ok, "{said}");
    assert!(notes.starts_with("\n- Waiting.\n"), "what still stands under Unreleased comes first: {notes}");
    assert!(
        notes.contains("- #1 Title of a\n  - What a gives.\n- #2 Title of b\n  - What b gives.\n"),
        "{notes}"
    );

    let release = |section: &str| {
        repo.write("CHANGELOG.md", &CHANGELOG.replace("- Waiting.", section));
        repo.commit("0.2.0's section");
        first_job(&repo, "main", "0.2.0", false, "a fix that cannot wait")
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
        let (said, ok, _) = first_job(&repo, "main", "0.2.0", false, blank);
        assert!(
            !ok && said.contains("::error::nobody has walked what this commit ships"),
            "{blank:?}: {said}"
        );
        assert!(said.contains("(none): web\n") && said.contains("tools/walk.sh record"), "{said}");
    }
    let (said, ok, notes) = first_job(&repo, "main", "0.2.0", false, "$(exit 1) cannot\n::error::wait");
    assert!(ok, "{said}");
    assert!(!said.contains("\n::error::"), "a line of its own is a command to the runner: {said}");
    let why = "**Released before it was walked by hand:** $(exit 1) cannot ::error::wait\n";
    assert_eq!(notes, format!("\n- A screen.\n\n\n{why}"));
    let (said, ok, notes) = first_job(&repo, "main", "0.0.0-rehearsal", true, "");
    assert!(ok && !notes.contains("walked"), "a rehearsal is not asked: {said}{notes}");
}
