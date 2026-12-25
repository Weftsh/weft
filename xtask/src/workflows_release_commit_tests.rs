//! Each way `release.yml` could release a commit nobody compared with main, or from another branch than main.

use super::super::release_problems;
use super::super::tests::{GOOD, changed};

const ON_MAIN: &str = "${{ github.ref == 'refs/heads/main' && 'release' || 'rehearsal' }}";

fn refused(text: &str, says: &str) {
    let found = release_problems("release.yml", text);
    assert!(found.len() == 1 && found[0].1.contains(says), "{says}: {found:?}");
}

/// `sign`, with this environment.
fn sign_in(environment: &str) -> String {
    let job = "  sign:\n    needs: pack\n";
    assert!(GOOD.contains(job));
    GOOD.replace(job, &format!("{job}    environment: {environment}\n"))
}

#[test]
fn refuses_the_environment_with_the_key_for_any_branch_but_main() {
    for fine in [ON_MAIN, "rehearsal"] {
        assert_eq!(release_problems("release.yml", &sign_in(fine)), Vec::new(), "{fine}");
    }
    for other in [
        // release.yml's own line, until #452.
        "${{ (github.ref == 'refs/heads/main' || startsWith(github.ref, 'refs/heads/release/v')) && 'release' || 'rehearsal' }}",
        "release",
        "${{ inputs.rehearse && 'rehearsal' || 'release' }}",
        "\n      name: release",
    ] {
        refused(&sign_in(other), "`sign` must say `environment: ");
    }
}

/// The step says so itself, beside the environment, whose settings no check here can read.
#[test]
fn refuses_to_hand_the_key_to_a_run_on_any_branch_but_main() {
    let with = |key: &str| {
        let job = "  sign:\n    needs: pack\n    runs-on: ubuntu-latest\n    steps:\n      - run: true\n";
        assert!(GOOD.contains(job));
        GOOD.replace(job, &format!("{job}        env:\n          WEFT_RELEASE_SIGNING_KEY: {key}\n"))
    };
    let main = "${{ github.ref == 'refs/heads/main' && secrets.WEFT_RELEASE_SIGNING_KEY || '' }}";
    assert_eq!(release_problems("release.yml", &with(main)), Vec::new());
    for other in [
        "${{ secrets.WEFT_RELEASE_SIGNING_KEY }}",
        "${{ startsWith(github.ref, 'refs/heads/') && secrets.WEFT_RELEASE_SIGNING_KEY || '' }}",
    ] {
        refused(&with(other), "`sign` must take the key as ");
    }
}

#[test]
fn refuses_a_release_of_a_commit_nobody_compared_with_main() {
    let asks = "      - run: bash tools/lib/release-commit.sh \"$COMMIT\" \"$GITHUB_SHA\"\n";
    refused(&GOOD.replace(asks, ""), "`check` job must run tools/lib/release-commit.sh");
    let hidden = asks.replace("- run", "- continue-on-error: true\n        run");
    refused(&GOOD.replace(asks, &hidden), "`check` job must run tools/lib/release-commit.sh");
}

#[test]
fn refuses_a_job_that_goes_by_the_commit_the_run_was_started_on() {
    let taken = "          ref: ${{ needs.check.outputs.commit }}\n";
    refused(&GOOD.replace(taken, ""), "`build-linux` must check out `ref: ");
    refused(&GOOD.replace(taken, "          ref: main\n"), "`build-linux` must check out `ref: ");
    for (from, to, job) in [
        (
            "          PRERELEASE: ${{ contains(inputs.version, '-') }}\n          COMMIT: ${{ needs.check.outputs.commit }}\n",
            "          PRERELEASE: ${{ contains(inputs.version, '-') }}\n          COMMIT: ${{ github.sha }}\n",
            "publish",
        ),
        ("--target \"$COMMIT\"", "--target \"$GITHUB_SHA\"", "publish"),
    ] {
        let found = changed("release.yml", from, to);
        assert!(
            found.len() == 1 && found[0].1.contains(&format!("`{job}` goes by the run's own")),
            "{found:?}"
        );
    }
    // GitHub reads `needs.check` as nothing there, and says so nowhere.
    let found =
        changed("release.yml", "needs: [check, build-linux, dashboard]", "needs: [build-linux, dashboard]");
    assert!(found.len() == 1 && found[0].1.contains("`pack` must need `check` itself"), "{found:?}");
}
