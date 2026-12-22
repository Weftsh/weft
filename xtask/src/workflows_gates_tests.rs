//! Fixtures for CI's required `gates` aggregator and npm Trusted Publishing OIDC (decisions 0208, 0105).

use super::jobs::{ci_gates_problems, jobs, npm_oidc_problems, problems as job_problems};
use super::shape;
use std::path::Path;

const GOOD_CI: &str = r#"
jobs:
  plan:
    runs-on: ubuntu-latest
    outputs:
      site: ${{ steps.want.outputs.site }}
    steps:
      - run: true
  rust:
    needs: plan
    steps:
      - run: true
  site:
    needs: plan
    if: needs.plan.outputs.site == 'true'
    steps:
      - run: true
  gates:
    if: always() && !cancelled()
    needs: [plan, rust, site]
    runs-on: ubuntu-latest
    steps:
      - name: Every CI leg green
        env:
          PLAN: ${{ needs.plan.result }}
          RUST: ${{ needs.rust.result }}
          SITE: ${{ needs.site.result }}
          WANT_SITE: ${{ needs.plan.outputs.site }}
        run: |
          [ "$PLAN" = success ]
          [ "$RUST" = success ]
          case "$WANT_SITE:$SITE" in true:success | false:skipped) ;; *) exit 1 ;; esac
"#;

const GOOD_NPM: &str = r#"
jobs:
  npm:
    permissions:
      contents: read
      id-token: write
    steps:
      - uses: actions/checkout@v5
      - uses: actions/setup-node@v4
        with:
          node-version-file: web/.node-version
      - run: npm publish --provenance --access public
"#;

#[test]
fn passes_the_repos_own_workflows_including_ci_and_release() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert_eq!(shape(&root), Vec::<String>::new());
}

#[test]
fn passes_a_complete_gates_aggregator() {
    assert_eq!(ci_gates_problems(GOOD_CI), Vec::new());
}

#[test]
fn rejects_gates_without_always_cancelled() {
    let text = GOOD_CI.replace("if: always() && !cancelled()", "if: always()");
    let found = ci_gates_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("always() && !cancelled()")), "{found:?}");
}

#[test]
fn rejects_gates_missing_a_needed_job() {
    let text = GOOD_CI.replace("needs: [plan, rust, site]", "needs: [plan, rust]");
    let found = ci_gates_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("gates.needs is missing `site`")), "{found:?}");
}

#[test]
fn rejects_gates_that_omit_a_jobs_result_check() {
    let text = GOOD_CI.replace("SITE: ${{ needs.site.result }}\n", "");
    let found = ci_gates_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("needs.site.result")), "{found:?}");
}

#[test]
fn rejects_ci_without_a_gates_job() {
    let text = "jobs:\n  plan:\n    steps:\n      - run: true\n";
    let found = ci_gates_problems(text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].1.contains("no `gates` job"), "{found:?}");
}

#[test]
fn passes_a_clean_oidc_npm_publish_job() {
    assert_eq!(npm_oidc_problems(GOOD_NPM), Vec::new());
}

#[test]
fn ignores_id_token_jobs_that_do_not_npm_publish() {
    let text = r#"
jobs:
  publish:
    permissions:
      id-token: write
    steps:
      - run: echo sigstore only
"#;
    assert_eq!(npm_oidc_problems(text), Vec::new());
}

#[test]
fn rejects_setup_node_registry_url_on_oidc_publish() {
    let text = GOOD_NPM.replace(
        "node-version-file: web/.node-version",
        "node-version-file: web/.node-version\n          registry-url: https://registry.npmjs.org",
    );
    let found = npm_oidc_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("registry-url")), "{found:?}");
}

#[test]
fn rejects_setup_node_cache_on_oidc_publish() {
    let text = GOOD_NPM.replace(
        "node-version-file: web/.node-version",
        "node-version-file: web/.node-version\n          cache: npm",
    );
    let found = npm_oidc_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("`cache:`")), "{found:?}");
}

#[test]
fn rejects_node_auth_token_on_oidc_publish() {
    let text = GOOD_NPM.replace(
        "- run: npm publish --provenance --access public",
        "- env:\n          NODE_AUTH_TOKEN: ${{ secrets.NPM_TOKEN }}\n        run: npm publish --provenance --access public",
    );
    let found = npm_oidc_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("NODE_AUTH_TOKEN")), "{found:?}");
}

#[test]
fn rejects_npm_token_on_oidc_publish() {
    let text = r#"
jobs:
  npm:
    permissions:
      id-token: write
    env:
      NPM_TOKEN: ${{ secrets.NPM_TOKEN }}
    steps:
      - uses: actions/setup-node@v4
        with:
          node-version: "20"
      - run: npm publish
"#;
    let found = npm_oidc_problems(text);
    assert!(found.iter().any(|(_, p)| p.contains("NPM_TOKEN")), "{found:?}");
}

#[test]
fn rejects_continue_on_error_on_npm_publish() {
    let text = GOOD_NPM.replace(
        "- run: npm publish --provenance --access public",
        "- continue-on-error: true\n        run: npm publish --provenance --access public",
    );
    let found = npm_oidc_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("continue-on-error")), "{found:?}");
}

#[test]
fn rejects_soft_pass_npm_publish() {
    let text = GOOD_NPM.replace(
        "npm publish --provenance --access public",
        "npm publish --provenance --access public || true",
    );
    let found = npm_oidc_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("|| true")), "{found:?}");
}

#[test]
fn rejects_double_quoted_soft_pass_npm_publish() {
    let text = GOOD_NPM.replace(
        "- run: npm publish --provenance --access public",
        r#"- run: "npm publish --access public || true""#,
    );
    let found = npm_oidc_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("|| true")), "{found:?}");
}

#[test]
fn rejects_single_quoted_soft_pass_npm_publish() {
    let text = GOOD_NPM.replace(
        "- run: npm publish --provenance --access public",
        "- run: 'npm publish --access public || true'",
    );
    let found = npm_oidc_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("|| true")), "{found:?}");
}

#[test]
fn rejects_quoted_npm_publish_with_setup_node_registry_url() {
    let text = GOOD_NPM
        .replace(
            "node-version-file: web/.node-version",
            "node-version-file: web/.node-version\n          registry-url: https://registry.npmjs.org",
        )
        .replace(
            "- run: npm publish --provenance --access public",
            r#"- run: "npm publish --provenance --access public""#,
        );
    let found = npm_oidc_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("registry-url")), "{found:?}");
}

#[test]
fn rejects_quoted_npm_publish_with_node_auth_token() {
    let text = GOOD_NPM.replace(
        "- run: npm publish --provenance --access public",
        "- env:\n          NODE_AUTH_TOKEN: ${{ secrets.NPM_TOKEN }}\n        run: \"npm publish --access public\"",
    );
    let found = npm_oidc_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("NODE_AUTH_TOKEN")), "{found:?}");
}

#[test]
fn keeps_unquoted_run_ending_with_a_quote() {
    let text = r#"
jobs:
  echo:
    steps:
      - run: echo "hi"
"#;
    let parsed = jobs(text);
    assert_eq!(parsed[0].steps[0].run.as_deref(), Some("echo \"hi\""));
}

#[test]
fn rejects_workflow_env_node_auth_token_on_oidc_publish() {
    let text = format!("env:\n  NODE_AUTH_TOKEN: ${{{{ secrets.NPM_TOKEN }}}}\n{GOOD_NPM}");
    let found = npm_oidc_problems(&text);
    assert!(
        found.iter().any(|(_, p)| p.contains("workflow `env:`") && p.contains("NODE_AUTH_TOKEN")),
        "{found:?}"
    );
}

#[test]
fn rejects_workflow_env_npm_token_after_jobs_on_oidc_publish() {
    let text = format!("{GOOD_NPM}\nenv:\n  NPM_TOKEN: ${{{{ secrets.NPM_TOKEN }}}}\n");
    let found = npm_oidc_problems(&text);
    assert!(found.iter().any(|(_, p)| p.contains("workflow `env:`") && p.contains("NPM_TOKEN")), "{found:?}");
}

#[test]
fn ignores_workflow_env_tokens_without_oidc_npm_publish() {
    let text = r#"
env:
  NODE_AUTH_TOKEN: ${{ secrets.NPM_TOKEN }}
  NPM_TOKEN: ${{ secrets.NPM_TOKEN }}
jobs:
  build:
    permissions:
      id-token: write
    steps:
      - run: echo no publish
  publish:
    steps:
      - run: npm publish
"#;
    assert_eq!(npm_oidc_problems(text), Vec::new());
}

#[test]
fn rejects_workflow_env_token_after_a_column_zero_comment() {
    let text = format!("env:\n# shared\n  NODE_AUTH_TOKEN: ${{{{ secrets.NPM_TOKEN }}}}\n{GOOD_NPM}");
    let found = npm_oidc_problems(&text);
    assert!(
        found.iter().any(|(_, p)| p.contains("workflow `env:`") && p.contains("NODE_AUTH_TOKEN")),
        "{found:?}"
    );
}

#[test]
fn keeps_scanning_jobs_after_a_column_zero_comment() {
    let text = r#"
jobs:
# parallel legs
  plan:
    steps:
      - run: true
  rust:
    steps:
      - run: true
  gates:
    if: always() && !cancelled()
    needs: [plan, rust]
    steps:
      - env:
          PLAN: ${{ needs.plan.result }}
          RUST: ${{ needs.rust.result }}
        run: |
          [ "$PLAN" = success ]
          [ "$RUST" = success ]
"#;
    assert_eq!(ci_gates_problems(text), Vec::new());
    assert_eq!(jobs(text).iter().map(|j| j.name.as_str()).collect::<Vec<_>>(), ["plan", "rust", "gates"]);
}

#[test]
fn keeps_scanning_a_job_body_after_a_shallow_comment() {
    let text = r#"
jobs:
  npm:
# oidc publish
    permissions:
      id-token: write
    steps:
      - uses: actions/setup-node@v4
        with:
          node-version: "20"
      - run: npm publish --access public
        env:
          NODE_AUTH_TOKEN: ${{ secrets.NPM_TOKEN }}
"#;
    let found = npm_oidc_problems(text);
    assert!(found.iter().any(|(_, p)| p.contains("NODE_AUTH_TOKEN")), "{found:?}");
    let npm = jobs(text).into_iter().find(|j| j.name == "npm").expect("npm job");
    assert!(npm.id_token_write);
}

#[test]
fn keeps_scanning_permissions_after_a_shallow_comment() {
    let text = r#"
jobs:
  npm:
    permissions:
# trusted publishing
      contents: read
      id-token: write
    steps:
      - run: npm publish --access public
        env:
          NPM_TOKEN: ${{ secrets.NPM_TOKEN }}
"#;
    let found = npm_oidc_problems(text);
    assert!(found.iter().any(|(_, p)| p.contains("NPM_TOKEN")), "{found:?}");
    assert!(jobs(text)[0].id_token_write);
}

#[test]
fn keeps_scanning_needs_after_a_shallow_comment() {
    let text = r#"
jobs:
  plan:
    steps:
      - run: true
  rust:
    steps:
      - run: true
  gates:
    if: always() && !cancelled()
    needs:
# every leg
      - plan
      - rust
    steps:
      - env:
          PLAN: ${{ needs.plan.result }}
          RUST: ${{ needs.rust.result }}
        run: |
          [ "$PLAN" = success ]
          [ "$RUST" = success ]
"#;
    // Empty problems means `needs:` listed both legs after the comment (missing needs would fail).
    assert_eq!(ci_gates_problems(text), Vec::new());
}

#[test]
fn job_problems_only_applies_ci_gates_to_ci_yml() {
    // A non-ci workflow may have a differently shaped gates job; only ci.yml is held to the aggregator rule.
    // (release.yml has its own graph checks in workflows_release.rs — use heavy.yml here, with 0215's shell default.)
    let other = "permissions:\n  contents: read\ndefaults:\n  run:\n    shell: bash\njobs:\n  gates:\n    steps:\n      - run: true\n";
    assert_eq!(job_problems("heavy.yml", other), Vec::new());
    assert!(!job_problems("ci.yml", other).is_empty());
}
