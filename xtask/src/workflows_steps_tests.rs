//! Each rule against the lines that broke it, as they stood in this repository's workflows.

use super::super::jobs;
use super::{deploys_what_ci_passes, problems};

const TOP: &str = "on:\n  push:\npermissions:\n  contents: read\n";
const SHELL: &str = "defaults:\n  run:\n    shell: bash\n";

fn said(name: &str, text: &str) -> String {
    problems(name, text, &jobs(text))
        .into_iter()
        .map(|(line, problem)| format!("{line}: {problem}\n"))
        .collect()
}

/// A workflow with one job whose body is `body`.
fn workflow(body: &str) -> String {
    format!("{TOP}{SHELL}jobs:\n  job:\n{body}")
}

fn step(run: &str) -> String {
    workflow(&format!("    steps:\n      - run: |\n          {run}\n"))
}

#[test]
fn refuses_a_workflow_whose_pipes_hide_a_failure() {
    let job = "jobs:\n  job:\n    steps:\n      - run: tar -c x | gzip > x.tar.gz\n";
    assert!(said("release.yml", &format!("{TOP}{job}")).contains("no `pipefail`"));
    // GitHub's own default, said out loud, has none either.
    let sh = "defaults:\n  run:\n    shell: sh\n";
    assert!(said("release.yml", &format!("{TOP}{sh}{job}")).contains("no `pipefail`"));
    assert_eq!(said("release.yml", &format!("{TOP}{SHELL}{job}")), "");
    let noted = "defaults:\n# Why.\n  run:\n    shell: bash\n";
    assert_eq!(said("release.yml", &format!("{TOP}{noted}{job}")), "");
    let one = workflow("    steps:\n      - shell: bash -e {0}\n        run: a | b\n");
    assert!(said("ci.yml", &one).contains("`shell: bash -e {0}` runs a step"));
}

/// ci.yml's own line: with it, a plan that could not be made skipped the site's and the dashboard's gates, and the run
/// was green.
#[test]
fn refuses_an_output_whose_command_may_have_failed() {
    let line = r#"echo "site=$(cargo xtask needs-site --base "$BASE")" >> "$GITHUB_OUTPUT""#;
    assert!(said("ci.yml", &step(line)).contains("may have failed"));
    assert!(
        said("ci.yml", &step(r#"echo "STORE=`pnpm store path`" >> $GITHUB_ENV"#)).contains("may have failed")
    );
    for kept in
        [r#"echo "site=$site" >> "$GITHUB_OUTPUT""#, r#"cargo xtask legs --base "$BASE" >> "$GITHUB_OUTPUT""#]
    {
        assert_eq!(said("ci.yml", &step(kept)), "", "{kept}");
    }
}

/// vendors.yml's own lines: every action of the job, and every crate's build script, could read the token.
#[test]
fn refuses_a_secret_every_step_can_read() {
    let token = "WEFT_DIGITALOCEAN_TOKEN: ${{ secrets.WEFT_DIGITALOCEAN_TOKEN }}\n";
    let steps = "    steps:\n      - run: cargo nextest run\n";
    let job = workflow(&format!("    env:\n      {token}{steps}"));
    assert!(said("vendors.yml", &job).contains("job `job` puts `WEFT_DIGITALOCEAN_TOKEN`"));
    let whole = format!("{TOP}{SHELL}env:\n  {token}jobs:\n  job:\n{steps}");
    assert!(said("vendors.yml", &whole).contains("every step"));
    let used =
        workflow(&format!("    steps:\n      - env:\n          {token}        run: cargo nextest run\n"));
    assert_eq!(said("vendors.yml", &used), "");
    // The key every page of the site carries is no secret.
    let public = workflow(&format!("    env:\n      KEY: ${{{{ secrets.WEFT_POSTHOG_KEY }}}}\n{steps}"));
    assert_eq!(said("vendors.yml", &public), "");
}

/// deploy.yml's own build: the hosted control plane was made without the key, and handed the servers it installed none.
#[test]
fn refuses_to_ship_a_build_that_knows_no_release_key() {
    let build = "    steps:\n      - name: Build\n        run: |\n          cargo build --release --locked --target \"$TARGET\" -p weft-control-plane\n";
    assert!(said("deploy-build.yml", &workflow(build)).contains("without WEFT_RELEASE_PUBLIC_KEY"));
    assert_eq!(said("ci.yml", &workflow(build)), "", "only what is shipped needs it");
    let keyed =
        format!("    env:\n      WEFT_RELEASE_PUBLIC_KEY: ${{{{ vars.WEFT_RELEASE_PUBLIC_KEY }}}}\n{build}");
    assert_eq!(said("deploy-build.yml", &workflow(&keyed)), "");
}

#[test]
fn holds_the_deploys_build_to_the_pushes_ci_starts_for() {
    let files = |build: &str, ci: &str| {
        let on = |paths: &str| {
            format!(
                "on:\n  push:\n    branches: [main]\n    # Why.\n    paths:\n{paths}  workflow_dispatch:\njobs:\n"
            )
        };
        vec![("ci.yml".to_owned(), on(ci)), ("deploy-build.yml".to_owned(), on(build))]
    };
    let (all, but_docs) = ("      - \"**\"\n", "      - \"**\"\n      - \"!docs/**\"\n");
    assert_eq!(deploys_what_ci_passes(&files(all, all)), None);
    assert!(deploys_what_ci_passes(&files(but_docs, all)).is_some_and(|said| said.contains("other pushes")));
    let noted = "      - \"**\"\n# Why.\n      - \"!docs/**\"\n";
    assert!(deploys_what_ci_passes(&files(noted, all)).is_some_and(|said| said.contains("other pushes")));
}
