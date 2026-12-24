//! Each rule against an action that breaks it, through `shape`, as `cargo xtask check` asks.

use std::path::Path;

use super::shape;

/// The first line of the first step in an action of these.
const FIRST: usize = 6;
const PINNED: &str = "actions/cache@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0";

fn action(steps: &str) -> String {
    format!("name: Ours\ndescription: Ours.\nruns:\n  using: composite\n  steps:\n{steps}")
}

/// What is said of a repository whose workflow `workflow` has `steps`, and with these files under `.github/actions`.
fn said_of(name: &str, workflow: &str, steps: &str, actions: &[(&str, &str)]) -> Vec<String> {
    let root = std::env::temp_dir().join(format!("xtask-actions-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("tools/ours.sh", "#!/usr/bin/env bash\n");
    let top = "permissions:\n  contents: read\ndefaults:\n  run:\n    shell: bash\n";
    write(&format!(".github/workflows/{workflow}"), &format!("{top}jobs:\n  job:\n    steps:\n{steps}"));
    for (path, text) in actions {
        write(&format!(".github/actions/{path}"), text);
    }
    let said = shape(&root);
    std::fs::remove_dir_all(&root).unwrap();
    said.into_iter().filter(|said| !said.contains("ci.yml")).collect()
}

/// What is said of an action whose steps are `steps`.
fn said(name: &str, steps: &str) -> Vec<String> {
    said_of(name, "nightly.yml", "      - run: true\n", &[("ours/action.yml", &action(steps))])
}

/// Held to be one problem, at `line` of the action, that says `why`.
fn refused(name: &str, steps: &str, line: usize, why: &str) {
    let said = said(name, steps);
    assert_eq!(said.len(), 1, "{name}: {said:?}");
    assert!(said[0].starts_with(&format!(".github/actions/ours/action.yml:{line}: ")), "{said:?}");
    assert!(said[0].contains(why), "{name}: {said:?}");
}

/// The gap as it was: this line passed in an action, and no workflow may have it.
#[test]
fn refuses_an_action_named_by_what_its_owner_can_move() {
    refused("tag", "    - uses: actions/cache@v4\n", FIRST, "its owner can move");
    assert_eq!(said("pinned", &format!("    - uses: {PINNED}\n")), Vec::<String>::new());
}

#[test]
fn reads_an_action_by_either_name_its_file_may_have() {
    let text = action("    - uses: actions/cache@v4\n");
    let said = said_of("yaml", "nightly.yml", "      - run: true\n", &[("ours/action.yaml", &text)]);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with(".github/actions/ours/action.yaml:6: "), "{said:?}");
}

#[test]
fn refuses_a_checkout_that_keeps_its_token() {
    let checkout = "    - run: true\n      shell: bash\n    - uses: actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09 # v5.1.0\n";
    refused("token", checkout, FIRST + 2, "persist-credentials: false");
    let drops = format!("{checkout}      with:\n        persist-credentials: false\n");
    assert_eq!(said("no-token", &drops), Vec::<String>::new());
}

#[test]
fn refuses_a_run_that_does_not_say_bash() {
    let why = "`shell: bash`";
    refused("no-shell", "    - name: It\n      run: a | b\n", FIRST, why);
    refused("sh", "    - run: a | b\n      shell: sh\n", FIRST, why);
    // A value handed to the step is not its shell, nor is a line of its script.
    refused("env", "    - env:\n        shell: bash\n      run: a | b\n", FIRST, why);
    refused("script", "    - run: |\n        shell: bash\n", FIRST, why);
    let bash = "    - env:\n        A: b\n      shell: bash # Why.\n      run: a | b\n";
    assert_eq!(said("bash", bash), Vec::<String>::new());
}

#[test]
fn refuses_a_line_that_loses_a_failure() {
    let step =
        "    - shell: bash\n      run: |\n        echo \"at=$(git rev-parse HEAD)\" >> \"$GITHUB_OUTPUT\"\n";
    refused("loses", step, FIRST + 2, "may have failed");
}

#[test]
fn refuses_to_read_a_step_that_is_not_there() {
    let steps = "    - id: made\n      shell: bash\n      run: echo\n    - if: steps.made.outcome == 'success'\n      shell: bash\n      run: echo\n";
    assert_eq!(said("made", steps), Vec::<String>::new());
    refused("renamed", &steps.replace("id: made", "id: makes"), FIRST + 3, "reads `steps.made`");
    // What it answers with stands above its steps.
    let answers = |id: &str| {
        let text = action(&format!("    - id: {id}\n      shell: bash\n      run: echo\n"));
        let outputs =
            "outputs:\n  kept:\n    description: It.\n    value: ${{ steps.made.outputs.kept }}\nruns:\n";
        let text = text.replace("runs:\n", outputs);
        said_of("answers", "nightly.yml", "      - run: true\n", &[("ours/action.yml", &text)])
    };
    assert_eq!(answers("made"), Vec::<String>::new());
    assert!(answers("makes")[0].starts_with(".github/actions/ours/action.yml:6: reads `steps.made`"));
}

#[test]
fn refuses_pnpm_outside_web() {
    refused("pnpm", "    - shell: bash\n      run: pnpm install\n", FIRST, "outside web/");
    let web = "    - shell: bash\n      run: cd web && pnpm install\n";
    assert_eq!(said("web", web), Vec::<String>::new());
}

#[test]
fn refuses_a_bash_script_started_with_sh() {
    refused("dash", "    - shell: bash\n      run: sh tools/ours.sh\n", FIRST + 1, "under dash");
}

/// What stopped a deploy in a workflow (#628) would stop what uses an action too.
#[test]
fn refuses_a_downloaded_release_with_no_cached_copy() {
    let install = "uses: taiki-e/install-action@cb21635faa06ceaf680d847699fdb2eecaf38b39 # v2.91.6\n      with:\n        tool: cargo-deny@0.22.3\n";
    refused("download", &format!("    - {install}"), FIRST, "no cached copy");
    let cache = format!(
        "    - id: tools\n      uses: {PINNED}\n      with:\n        path: ~/.cargo/bin/cargo-deny\n        key: tools-cargo-deny@0.22.3\n"
    );
    let cached = format!("{cache}    - if: steps.tools.outputs.cache-hit != 'true'\n      {install}");
    assert_eq!(said("cached", &cached), Vec::<String>::new());
}

/// Each rule above reads the steps, so an action with none it can find would pass them all.
#[test]
fn refuses_an_action_whose_steps_it_cannot_read() {
    let docker = "runs:\n  using: docker\n  image: docker://alpine:3\n";
    // YAML takes a list that stands no deeper than its key.
    let flat = "runs:\n  using: composite\n  steps:\n  - run: a | b\n";
    for (name, text) in [("docker", docker), ("flat", flat)] {
        let said = said_of(name, "nightly.yml", "      - run: true\n", &[("ours/action.yml", text)]);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].starts_with(".github/actions/ours/action.yml:1: "), "{said:?}");
        assert!(said[0].contains("no steps"), "{said:?}");
    }
}

#[test]
fn refuses_an_action_of_ours_that_is_not_there() {
    let ours = action("    - run: true\n      shell: bash\n");
    let there = [("ours/action.yml", ours.as_str())];
    let uses = |name: &str, action: &str| {
        said_of(name, "nightly.yml", &format!("      - run: true\n      - uses: {action}\n"), &there)
    };
    assert_eq!(uses("there", "./.github/actions/ours # Why."), Vec::<String>::new());
    // One that stands elsewhere is one these rules do not read.
    for (name, action) in [("gone", "./.github/actions/our"), ("elsewhere", "./tools/ours")] {
        let said = uses(name, action);
        assert_eq!(said.len(), 1, "{action}: {said:?}");
        assert!(said[0].starts_with(".github/workflows/nightly.yml:10: "), "{said:?}");
        assert!(said[0].contains(action), "{said:?}");
    }
    // An action may use another one too.
    refused("nested", "    - uses: ./.github/actions/gone\n", FIRST, "./.github/actions/gone");
}

/// The rules for what ships (no cache, no key beside a dependency) read a workflow's own steps, not an action's.
#[test]
fn refuses_an_action_of_ours_in_a_workflow_that_ships() {
    let ours = action("    - run: true\n      shell: bash\n");
    for ships in ["release.yml", "deploy-build.yml", "deploy.yml"] {
        let steps = "      - uses: ./.github/actions/ours\n";
        let said = said_of(ships, ships, steps, &[("ours/action.yml", &ours)]);
        let at = format!(".github/workflows/{ships}:9: ");
        assert!(
            said.iter().any(|said| said.starts_with(&at) && said.contains("what is shipped")),
            "{said:?}"
        );
    }
}

#[test]
fn holds_the_repos_own_actions() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert!(root.join(".github/actions/walk/action.yml").is_file());
    assert_eq!(shape(&root), Vec::<String>::new());
}
