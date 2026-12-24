//! The two jobs of `release.yml` that install what it published (`try-linux`, `try-macos`): they are there, they hold
//! nothing, and nothing waits for them.

use super::super::super::{Job, jobs};
use super::super::release_problems;
use super::super::tests::GOOD;

const RELEASE: &str = include_str!("../../.github/workflows/release.yml");
const TRIED: [&str; 2] = ["try-linux", "try-macos"];

/// The good workflow with `from` replaced in the job `name` alone.
fn with(name: &str, from: &str, to: &str) -> String {
    let (before, job) = GOOD.split_once(&format!("  {name}:\n")).unwrap();
    assert!(job.contains(from), "{name} has no {from}");
    format!("{before}  {name}:\n{}", job.replacen(from, to, 1))
}

/// Holds that `text` has one problem, of the job `name`, which says `says`.
fn refused(text: &str, name: &str, says: &str) {
    let found = release_problems("release.yml", text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found.iter().all(|(_, p)| p.contains(&format!("`{name}`")) && p.contains(says)), "{found:?}");
}

#[test]
fn rejects_a_release_that_nobody_installs_after_it_is_out() {
    for name in TRIED {
        refused(&GOOD.replace(&format!("  {name}:\n"), "  other:\n"), name, "tools/lib/try-release.sh");
        refused(
            &with(name, "tools/lib/try-release.sh", "tools/lib/other.sh"),
            name,
            "tools/lib/try-release.sh",
        );
        let hidden = with(name, "      - run: bash", "      - continue-on-error: true\n        run: bash");
        refused(&hidden, name, "tools/lib/try-release.sh");
    }
}

#[test]
fn rejects_a_trial_that_is_green_when_the_release_does_not_install() {
    const CALL: &str = r#"bash tools/lib/try-release.sh "$VERSION""#;
    for name in TRIED {
        for soft in ["true", "${{ true }}"] {
            let job = format!("    continue-on-error: {soft}\n    steps:\n");
            refused(&with(name, "    steps:\n", &job), name, "red when that fails");
        }
        for run in [
            format!("{CALL} || true"),
            format!("{CALL} ||:"),
            format!("{CALL}; true"),
            format!("{CALL} | tee out"),
            format!("{CALL} &"),
            format!("! {CALL}"),
            format!("if {CALL}; then echo; fi"),
            format!("echo {CALL}"),
            format!("|\n          set +e\n          {CALL}\n          true"),
            format!("|\n          case x in\n            *) {CALL} ;;\n          esac || true"),
        ] {
            refused(&with(name, CALL, &run), name, "red when that fails");
        }
    }
}

#[test]
fn rejects_one_that_holds_anything_while_it_runs_the_program_just_built() {
    for name in TRIED {
        let run = "    steps:\n";
        for held in [
            "    env:\n      KEY: ${{ secrets.WEFT_RELEASE_SIGNING_KEY }}\n    steps:\n",
            "    env:\n      ALL: ${{ toJSON(secrets) }}\n    steps:\n",
            "    env:\n      GH_TOKEN: ${{ github.token }}\n    steps:\n",
        ] {
            refused(&with(name, run, held), name, "reads a secret or a token");
        }
        refused(&with(name, run, "    environment: release\n    steps:\n"), name, "no `environment`");
        for beyond in [
            "contents: write",
            "contents: read\n      id-token: write",
            "contents: read\n      actions: read",
        ] {
            refused(&with(name, "contents: read", beyond), name, "`contents: read`");
        }
        let unsaid = with(name, "    permissions:\n      contents: read\n", "");
        refused(&unsaid, name, "`contents: read`");
        refused(
            &with(name, "    permissions:\n      contents: read\n", "    permissions: write-all\n"),
            name,
            "`contents: read`",
        );
    }
}

#[test]
fn rejects_a_job_that_waits_for_one() {
    for name in TRIED {
        let npm =
            GOOD.replace("  npm:\n    needs: publish\n", &format!("  npm:\n    needs: [publish, {name}]\n"));
        refused(&npm, "npm", &format!("`{name}`"));
    }
}

fn job<'a>(jobs: &'a [Job], name: &str) -> &'a Job {
    jobs.iter().find(|job| job.name == name).unwrap()
}

#[test]
fn each_runs_after_what_it_tries_is_out_and_never_in_a_rehearsal() {
    let jobs = jobs(RELEASE);
    let (linux, mac) = (job(&jobs, "try-linux"), job(&jobs, "try-macos"));
    assert_eq!(
        (&linux.needs[..], &mac.needs[..]),
        (&["publish".to_owned()][..], &["publish-macos".to_owned()][..])
    );
    assert_eq!(mac.runs_on, ["macos-latest"]);
    assert_eq!(linux.if_condition.as_deref(), Some("${{ !inputs.rehearse }}"));
    // On a real release `rehearsal` is skipped, and GitHub skips what stands behind a skipped job unless its `if` says
    // when it runs.
    assert_eq!(
        mac.if_condition.as_deref(),
        Some("${{ !cancelled() && !inputs.rehearse && needs.publish-macos.result == 'success' }}")
    );
}

#[test]
fn each_takes_the_installer_the_documents_name_but_for_a_version_github_does_not_call_the_latest() {
    let jobs = jobs(RELEASE);
    for name in TRIED {
        let step = job(&jobs, name).steps.iter().find_map(|step| step.run.as_deref()).unwrap();
        // The script's own place, taken by one that says what it was given.
        let step = step.replace("bash tools/lib/try-release.sh", "echo");
        for (version, given) in [("0.1.18", "0.1.18 --latest\n"), ("0.2.0-rc.1", "0.2.0-rc.1\n")] {
            let out = crate::test_programs::program("bash")
                .args(["-eo", "pipefail", "-c", &step])
                .env("VERSION", version)
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout), given, "{name}");
        }
    }
}
