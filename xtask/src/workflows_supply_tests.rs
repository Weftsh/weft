//! Each rule against the lines that broke it, as they stood in this repository's workflows.

use super::problems;
use crate::test_programs::program;

const CHECKOUT: &str = "      - uses: actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09 # v5.1.0
        with:
          persist-credentials: false
";

/// A workflow with one job, `job`, whose body is `body`.
fn workflow(body: &str) -> String {
    format!(
        "on:\n  push:\npermissions:\n  contents: read\ndefaults:\n  run:\n    shell: bash\njobs:\n  job:\n    runs-on: ubuntu-latest\n{body}"
    )
}

fn said(name: &str, text: &str) -> String {
    problems(name, text).into_iter().map(|(line, problem)| format!("{line}: {problem}\n")).collect()
}

#[test]
fn takes_an_action_named_by_its_commit_with_its_version_beside_it() {
    assert_eq!(said("ci.yml", &workflow(&format!("    steps:\n{CHECKOUT}"))), "");
    assert_eq!(said("ci.yml", &workflow("    steps:\n      - uses: ./.github/actions/ours\n")), "");
}

#[test]
fn refuses_an_action_named_by_anything_its_owner_can_move() {
    for uses in [
        "actions/setup-node@v4",
        "softprops/action-gh-release@v2",
        "Swatinem/rust-cache@main",
        "taiki-e/install-action@cb21635",
        // A commit with nothing to say which release it is, and a comment that names no whole version.
        "taiki-e/install-action@cb21635faa06ceaf680d847699fdb2eecaf38b39",
        "taiki-e/install-action@cb21635faa06ceaf680d847699fdb2eecaf38b39 # v2",
        "docker://alpine:3",
    ] {
        for line in [format!("      - uses: {uses}\n"), format!("      - name: It\n        uses: {uses}\n")] {
            let found = said("ci.yml", &workflow(&format!("    steps:\n{line}")));
            assert!(found.contains("its owner can move"), "{uses}: {found}");
        }
    }
}

#[test]
fn refuses_a_checkout_that_leaves_the_token_behind() {
    for with in [
        "",
        "        with:\n          fetch-depth: 1\n",
        "        with:\n          persist-credentials: true\n",
    ] {
        let step = format!(
            "      - uses: actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09 # v5.1.0\n{with}"
        );
        let found = said("ci.yml", &workflow(&format!("    steps:\n{step}")));
        assert!(found.contains("persist-credentials: false"), "{with:?}: {found}");
    }
}

#[test]
fn refuses_a_workflow_that_says_nothing_of_its_permissions_or_may_write_as_a_whole() {
    let silent = "on:\n  push:\njobs:\n  job:\n    steps:\n      - run: true\n";
    assert!(said("ci.yml", silent).contains("does not say its `permissions:`"));
    for grant in [
        "permissions: write-all\n",
        "permissions:\n  contents: write\n",
        "permissions:\n  # Why.\n  packages: write # x\n",
    ] {
        let text = format!("on:\n  push:\n{grant}jobs:\n  job:\n    steps:\n      - run: true\n");
        assert!(said("ci.yml", &text).contains("the whole workflow may"), "{grant}");
    }
}

#[test]
fn refuses_a_job_that_may_write_what_no_decision_gave_it() {
    let body =
        "    permissions:\n      contents: read\n      pull-requests: write\n    steps:\n      - run: true\n";
    assert!(said("ci.yml", &workflow(body)).contains("may write `pull-requests`"));
    let all = "    permissions: write-all\n    steps:\n      - run: true\n";
    assert!(said("ci.yml", &workflow(all)).contains("may write `write-all`"));
}

/// A comment stands anywhere in YAML: one in the first column ended every block read here, and hid what came after it.
#[test]
fn reads_on_past_a_comment_in_the_first_column() {
    let job = "# Why.\n    permissions:\n# Why.\n      contents: write\n    steps: []\n";
    assert!(said("ci.yml", &workflow(job)).contains("job `job` may write `contents`"));
    let top = workflow("    steps: []\n").replace("  contents: read", "# Why.\n  contents: write");
    assert!(said("ci.yml", &top).contains("the whole workflow may `contents: write`"));
}

#[test]
fn refuses_a_trigger_that_runs_a_strangers_code_with_our_secrets() {
    for on in [
        "on: pull_request_target\n",
        "on: [push, pull_request_target]\n",
        "on:\n  pull_request_target:\n",
        "on: { push: { branches: ['#1'] }, pull_request_target: {} }\n",
    ] {
        let text =
            format!("{on}permissions:\n  contents: read\njobs:\n  job:\n    steps:\n      - run: true\n");
        assert!(said("cla.yml", &text).contains("may run a stranger's code"), "{on}");
    }
    let spoken_of = workflow("    steps:\n      - run: true # never pull_request_target\n");
    assert_eq!(said("cla.yml", &spoken_of), "");
}

#[test]
fn refuses_a_cache_in_what_is_shipped_and_nowhere_else() {
    for step in [
        "      - uses: Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0 # v2.9.3\n        with:\n          shared-key: release-x86_64-unknown-linux-musl\n          save-if: true\n",
        "      - uses: actions/cache@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0\n        with:\n          path: x\n",
        "      - uses: actions/cache/restore@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0\n",
        "      - uses: actions/setup-node@49933ea5288caeca8642d1e84afbd3f7d6820020 # v4.4.0\n        with:\n          cache: pnpm\n",
    ] {
        let text = workflow(&format!("    steps:\n{step}"));
        assert!(said("release.yml", &text).contains("build it from nothing"), "{step}");
        assert!(said("deploy-build.yml", &text).contains("build it from nothing"), "{step}");
        assert_eq!(said("ci.yml", &text), "", "{step}");
    }
}

/// The release's `publish` job and deploy.yml's one job, as they were: the signing key beside a third party's action,
/// the server's root key beside every dependency's build script.
#[test]
fn refuses_a_key_in_a_job_that_runs_what_others_wrote() {
    let key = "      - env:\n          DEPLOY_KEY: ${{ secrets.WEFT_DEPLOY_SSH_KEY }}\n        run: printf '%s' \"$DEPLOY_KEY\" > key\n";
    let action = "      - uses: anchore/sbom-action@e22c389904149dbc22b58101806040fa8d37a610 # v0.24.0\n";
    let found =
        said("release.yml", &workflow(&format!("    environment: release\n    steps:\n{action}{key}")));
    assert!(found.contains("holds a key and runs `anchore/sbom-action`"), "{found}");
    for run in [
        "pnpm install --frozen-lockfile",
        "corepack enable",
        "CARGO_TERM_COLOR=never cargo build --release",
        "cd web && (pnpm --dir site run build)",
        "sudo npm install -g npm@11",
        "npx something",
        "if npm ci; then true; fi",
    ] {
        let text = workflow(&format!("    environment: production\n    steps:\n      - run: {run}\n{key}"));
        assert!(said("deploy.yml", &text).contains("which runs what a dependency brought"), "{run}");
        // The same command beside no key is what the building jobs do.
        let building =
            format!("    env:\n      WEFT_RELEASE_PUBLIC_KEY: x\n    steps:\n      - run: {run}\n");
        assert_eq!(said("deploy.yml", &workflow(&building)), "", "{run}");
    }
}

#[test]
fn refuses_a_secret_read_outside_an_environment() {
    let key = "    steps:\n      - env:\n          KEY: ${{ secrets.WEFT_RELEASE_SIGNING_KEY }}\n        run: sign\n";
    assert!(said("release.yml", &workflow(key)).contains("with no `environment:`"));
    assert_eq!(said("release.yml", &workflow(&format!("    environment: release\n{key}"))), "");
    // Every secret at once, however it is written.
    for all in ["${{ toJSON(secrets) }}", "${{ secrets['WEFT_RELEASE_SIGNING_KEY'] }}"] {
        let text = workflow(&format!("    steps:\n      - env:\n          KEY: {all}\n        run: sign\n"));
        assert!(said("release.yml", &text).contains("with no `environment:`"), "{all}");
    }
    // The key every page of the site carries is no secret.
    let public =
        "    steps:\n      - env:\n          KEY: ${{ secrets.WEFT_POSTHOG_KEY }}\n        run: pnpm build\n";
    assert_eq!(said("deploy.yml", &workflow(public)), "");
}

#[test]
fn takes_no_line_of_a_step_for_the_jobs_environment() {
    for step in [
        "      - run: |\n          environment: release\n",
        "      - uses: actions/github-script@cb21635faa06ceaf680d847699fdb2eecaf38b39 # v7.0.1\n        with:\n          environment: release\n",
    ] {
        let text = workflow(&format!("    steps:\n{step}        env:\n          T: ${{{{ secrets.T }}}}\n"));
        assert!(said("release.yml", &text).contains("with no `environment:`"), "{step}");
    }
}

const WARM: &str = include_str!("../../.github/workflows/warm.yml");

/// warm.yml with `step` as the first step of its job `job`.
fn warm_with(job: &str, step: &str) -> String {
    let (before, body) = WARM.split_once(&format!("\n  {job}:\n")).unwrap();
    let (head, steps) = body.split_once("    steps:\n").unwrap();
    format!("{before}\n  {job}:\n{head}    steps:\n{step}{steps}")
}

/// What every cloud session starts with is built from nothing, and put up by a job that runs no dependency's code
/// (decision 0253).
#[test]
fn holds_the_warm_dependencies_to_what_is_shipped() {
    assert_eq!(said("warm.yml", WARM), "");
    let cache = "      - uses: Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0 # v2.9.3\n";
    assert!(said("warm.yml", &warm_with("build", cache)).contains("build it from nothing"));
    let cargo = "      - run: cargo test --workspace --no-run\n";
    assert!(
        said("warm.yml", &warm_with("publish", cargo)).contains("`publish` holds a key and runs `cargo`")
    );
    let action =
        "      - uses: softprops/action-gh-release@cb21635faa06ceaf680d847699fdb2eecaf38b39 # v2.0.0\n";
    assert!(said("warm.yml", &warm_with("publish", action)).contains("which is not GitHub's own"));
    let grant = "    permissions:\n      contents: write\n";
    let build = WARM.replace("\n  build:\n", &format!("\n  build:\n{grant}"));
    assert!(said("warm.yml", &build).contains("job `build` may write `contents`"));
}

/// The rule of `specs/tla/WarmDependencies.tla` that no script can keep: a run asks, builds and puts up in one turn. Its
/// steps in that turn are `tools/lib/warm-publish_test.sh`'s.
#[test]
fn one_run_at_a_time_keeps_the_warm_dependencies() {
    let top = |key: &str| {
        let (_, block) = WARM.split_once(&format!("\n{key}:\n")).unwrap();
        block.lines().take_while(|line| line.starts_with(' ')).map(str::trim).collect::<Vec<_>>()
    };
    assert_eq!(top("on"), ["push:", "branches: [main]"]);
    assert_eq!(top("concurrency"), ["group: warm-dependencies", "cancel-in-progress: false"]);
    let order: Vec<_> = super::jobs(WARM).into_iter().map(|job| (job.name, job.needs)).collect();
    let needs = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        order,
        [
            ("ask".to_owned(), needs(&[])),
            ("build".to_owned(), needs(&["ask"])),
            ("publish".to_owned(), needs(&["ask", "build"])),
        ]
    );
}

#[test]
fn holds_this_repositorys_own_workflows() {
    let dir = crate::own_tree::file(".github/workflows");
    let mut read = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(said(&name, &std::fs::read_to_string(&path).unwrap()), "", "{name}");
        read += 1;
    }
    assert!(read >= 8, "{read} workflows read");
}

/// With no action named, the script looks for a newer release of each one in use, those an action of ours uses too.
#[test]
fn the_pin_script_reads_the_actions_an_action_of_ours_uses() {
    let root = std::env::temp_dir().join(format!("xtask-pin-actions-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (old, new) = ("a".repeat(40), "b".repeat(40));
    let git = format!("#!/bin/sh\nprintf '{new}\\trefs/tags/v1.2.4\\n'\n");
    for (file, text) in [
        ("tools/pin-actions.sh", include_str!("../../tools/pin-actions.sh").to_owned()),
        ("bin/git", git),
        (".github/workflows/ci.yml", format!("      - uses: some/workflow@{old} # v1.2.3\n")),
        (".github/actions/ours/action.yml", format!("    - uses: some/action@{old} # v1.2.3\n")),
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let script = "chmod +x \"$1/bin/git\" && PATH=\"$1/bin:$PATH\" bash \"$1/tools/pin-actions.sh\"";
    let out = program("bash").args(["-c", script, "_"]).arg(&root).output().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    let said = String::from_utf8(out.stdout).unwrap();
    for name in ["workflow", "action"] {
        assert!(said.contains(&format!("+ some/{name}@{new} # v1.2.4")), "{name}: {said}");
    }
}
