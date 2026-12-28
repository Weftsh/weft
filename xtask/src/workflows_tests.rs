use super::{
    RUST_JOB_HEADROOM_MINUTES, RUST_STEP_MINUTES_FLOOR, ends_yaml_block, problems, rust_job_timeout_minutes,
    rust_timeout_budget, shape,
};
use crate::affected::Plan;
use crate::own_tree::{file, whole};

/// Deploy run 50524990188's marketing-site step, as it was before the fix: `pnpm --dir site run build` from the
/// repo's root.
const BROKEN: &str = r#"jobs:
  deploy:
    steps:
      - name: The marketing site (web/site), pointed at app.weft.sh
        env:
          PUBLIC_POSTHOG_HOST: https://us.i.posthog.com
        run: |
          [ -n "$PUBLIC_POSTHOG_KEY" ] || { echo "::error::the WEFT_POSTHOG_KEY secret is not set"; exit 1; }
          pnpm --dir site run build
          grep -q 'https://app.weft.sh/v1/auth/github' web/site/dist/index.html
"#;

/// The same step with the fix, `working-directory: web`.
const FIXED: &str = r#"jobs:
  deploy:
    steps:
      - name: The marketing site (web/site), pointed at app.weft.sh
        env:
          PUBLIC_POSTHOG_HOST: https://us.i.posthog.com
        working-directory: web
        run: |
          [ -n "$PUBLIC_POSTHOG_KEY" ] || { echo "::error::the WEFT_POSTHOG_KEY secret is not set"; exit 1; }
          pnpm --dir site run build
          grep -q 'https://app.weft.sh/v1/auth/github' site/dist/index.html
"#;

#[test]
fn passes_the_repos_own_workflows() {
    assert_eq!(shape(whole()), Vec::<String>::new());
}

#[test]
fn rejects_the_site_build_that_failed_deploy_run_50524990188() {
    let found = problems(BROKEN);
    assert_eq!(found.len(), 1, "{found:?}");
    let (line, problem) = found.first().cloned().unwrap_or_default();
    assert_eq!(line, 4);
    assert!(problem.contains("pnpm --dir site run build"), "{problem}");
    assert!(problem.contains("working-directory: web"), "{problem}");
}

#[test]
fn passes_the_fixed_site_build() {
    assert_eq!(problems(FIXED), Vec::new());
}

/// The quotes are YAML's, not the shell's: with them the whole script was one word, and passed (#1802).
#[test]
fn refuses_a_quoted_script_that_runs_pnpm_outside_web() {
    for run in [r#""pnpm install""#, "'pnpm install'"] {
        let found = problems(&format!("jobs:\n  a:\n    steps:\n      - run: {run}\n"));
        assert_eq!(found.len(), 1, "{run}: {found:?}");
        assert!(found[0].1.contains("the step `pnpm install`"), "{found:?}");
    }
}

#[test]
fn passes_pnpm_run_from_web_by_the_step_itself() {
    for run in [
        "corepack enable && cd web && pnpm install --frozen-lockfile && pnpm --dir dashboard run build",
        "corepack enable && echo \"PNPM_STORE=$(cd web && pnpm store path)\" >> \"$GITHUB_ENV\"",
        "(cd web && pnpm install)",
    ] {
        let text = format!("jobs:\n  j:\n    steps:\n      - run: {run}\n");
        assert_eq!(problems(&text), Vec::new(), "{run}");
    }
    let sdk = "jobs:\n  j:\n    steps:\n      - working-directory: web/app-sdk\n        run: |\n          pnpm run test\n";
    assert_eq!(problems(sdk), Vec::new());
}

#[test]
fn rejects_pnpm_outside_web() {
    for step in [
        "      - run: pnpm install --frozen-lockfile\n",
        "      - run: pnpm --dir dashboard run build\n        working-directory: web/dashboard/..\n",
        "      - run: cd website && pnpm install\n",
        "      - run: |\n          cd web\n          pnpm install\n          cd ..\n          pnpm --dir site run build\n",
        "      - run: corepack pnpm install\n",
        "      - run: pnpm store path\n",
    ] {
        let text = format!("jobs:\n  j:\n    steps:\n{step}      - uses: actions/checkout@v5\n");
        assert_eq!(problems(&text).len(), 1, "{step}");
    }
}

#[test]
fn ignores_pnpm_named_outside_a_command() {
    let text = "jobs:\n  j:\n    steps:\n      - run: echo pnpm is pinned\n      - run: |\n          # pnpm --dir site\n          ls\n";
    assert_eq!(problems(text), Vec::new());
}

#[test]
fn holds_the_rust_job_timeout_above_the_gates_step_budget() {
    // Run 50892613474: every gate green in 11m56s, then the 12-minute step timeout killed CI.
    assert!(Plan::EVERYTHING.gate_minutes() >= RUST_STEP_MINUTES_FLOOR);
    let ci = std::fs::read_to_string(file(".github/workflows/ci.yml")).expect("ci.yml");
    let job = rust_job_timeout_minutes(&ci).expect("rust job timeout-minutes");
    assert!(
        job >= Plan::EVERYTHING.gate_minutes().saturating_add(RUST_JOB_HEADROOM_MINUTES),
        "rust job {job} must leave {RUST_JOB_HEADROOM_MINUTES}m above step {}",
        Plan::EVERYTHING.gate_minutes()
    );
    assert_eq!(rust_timeout_budget(&ci), Vec::<String>::new());
}

#[test]
fn rejects_a_rust_job_timeout_that_races_the_gates_step() {
    let tight = "jobs:\n  rust:\n    timeout-minutes: 12\n    steps:\n      - run: true\n";
    let found = rust_timeout_budget(tight);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("timeout-minutes is 12"), "{found:?}");
    assert!(found[0].contains(&RUST_JOB_HEADROOM_MINUTES.to_string()), "{found:?}");
}

#[test]
fn reads_the_rust_job_timeout_and_ignores_a_step_timeout() {
    let text = "jobs:\n  rust:\n    timeout-minutes: 25\n    steps:\n      - name: gates\n        timeout-minutes: 12\n        run: true\n  site:\n    timeout-minutes: 15\n";
    assert_eq!(rust_job_timeout_minutes(text), Some(25));
}

#[test]
fn ends_yaml_block_ignores_empty_and_hash_comments() {
    assert!(!ends_yaml_block("", 0));
    assert!(!ends_yaml_block("   ", 2));
    assert!(!ends_yaml_block("# column 0", 0));
    assert!(!ends_yaml_block("  # shallow", 2));
    assert!(!ends_yaml_block("    deeper: x", 2));
    assert!(ends_yaml_block("peer:", 0));
    assert!(ends_yaml_block("  peer:", 2));
    assert!(ends_yaml_block("steps:", 0));
}

#[test]
fn reads_rust_job_timeout_after_a_column_zero_comment() {
    let text = "jobs:\n  rust:\n# budget\n    timeout-minutes: 25\n    steps:\n      - run: true\n";
    assert_eq!(rust_job_timeout_minutes(text), Some(25));
}

#[test]
fn finds_pnpm_outside_web_after_a_steps_comment() {
    let text = "jobs:\n  j:\n    steps:\n# install\n      - run: pnpm install --frozen-lockfile\n";
    assert_eq!(problems(text).len(), 1, "{:?}", problems(text));
}

#[test]
fn block_scalar_run_still_ends_on_a_shallow_hash_comment() {
    // A `#` at indent <= the `run:` key ends a `|` / `>` scalar (YAML). The following
    // `pnpm` line is then outside the script, so the outside-web lint must not see it.
    let text = "jobs:\n  j:\n    steps:\n      - run: |\n          echo prepare\n# ends the scalar\n          pnpm install\n";
    assert_eq!(problems(text), Vec::new());
}
