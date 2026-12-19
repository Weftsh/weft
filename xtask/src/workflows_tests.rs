use std::path::Path;

use super::{problems, shape};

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
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert_eq!(shape(&root), Vec::<String>::new());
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
