use super::release_problems;
use crate::test_programs::program;

/// The shape release.yml must keep: Linux publish never waits on macos-latest (decision 0216).
pub(super) const GOOD: &str = r#"
name: Release
run-name: "${{ inputs.rehearse && 'Rehearse' || 'Release' }} ${{ inputs.version }} at ${{ inputs.commit || github.sha }}"
concurrency:
  group: ${{ inputs.rehearse && format('rehearse-{0}', github.run_id) || format('release-{0}', inputs.version) }}
  cancel-in-progress: false
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - run: bash tools/lib/release-commit.sh "$COMMIT" "$GITHUB_SHA"
      - run: sh tools/lib/release-before.sh CHANGELOG.md $released
  build-linux:
    needs: check
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v5
        with:
          ref: ${{ needs.check.outputs.commit }}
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
  try-linux:
    needs: publish
    runs-on: ubuntu-latest
    permissions:
      contents: read
    steps:
      - run: bash tools/lib/try-release.sh "$VERSION"
  try-macos:
    needs: publish-macos
    runs-on: macos-latest
    permissions:
      contents: read
    steps:
      - run: bash tools/lib/try-release.sh "$VERSION"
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
        let out = program("bash")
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
pub(super) fn changed(file: &str, from: &str, to: &str) -> Vec<(usize, String)> {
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
            "run-name: \"${{ inputs.rehearse && 'Rehearse' || 'Release' }} ${{ inputs.version }} at ${{ inputs.commit || github.sha }}\"\n",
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
