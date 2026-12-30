//! What starts each web gate. These lists are written by hand; `affected_web_tests.rs` holds the dashboard's to the files
//! that say what its gate starts, and `affected_web_reads.rs`, in every run of the static checks, the site's.

use super::CI_WORKFLOW;

/// What every web package shares, and how the web gates run (the workflow, and the part of xtask that runs them,
/// not its fuzz, mutants or coverage commands): inputs of every web gate.
pub(super) const WEB_SHARED: [&str; 15] = [
    // The root's: pnpm's version for whoever starts it there.
    "package.json",
    "web/package.json",
    "web/pnpm-lock.yaml",
    "web/pnpm-workspace.yaml",
    "web/.node-version",
    // Shared Playwright UI/API/visual helpers used by site and dashboard gates (WEF-84).
    "web/guardrails/",
    CI_WORKFLOW,
    "xtask/src/gates.rs",
    "xtask/src/legs.rs",
    "xtask/src/background.rs",
    "xtask/src/web_rules.rs",
    "xtask/src/site.rs",
    "xtask/src/dashboard.rs",
    "xtask/src/app_sdk.rs",
    "xtask/src/web_suites.rs",
];
/// Inputs of ESLint and Prettier (decision 0128) beyond what every web package shares: everything they read is in
/// `web/`, their configuration with it, and the xtask code that runs them alone. And what the walk's browser tests, which
/// run once the lint has installed Playwright, are and import.
pub(super) const WEB_LINT_INPUTS: [&str; 9] = [
    "web/",
    "xtask/src/web_lint.rs",
    "tools/walk/browser.",
    "tools/walk/press.",
    "tools/walk/lib.mjs",
    "tools/walk/normalise.mjs",
    "tools/walk/send.mjs",
    "tools/walk/stack.mjs",
    "tools/walk/transcript.mjs",
];
/// Inputs of the marketing site's gate beyond what every web package shares: the site, its scenarios, the agent skill
/// it serves, the guides it renders at /docs (decision 0104), production's Caddyfile, whose redirects its server reads,
/// what its tests hold its pages to (the API's document, the commands its tools give, and what the domain answers for a
/// cron schedule, with the parser that answers it), and what answers its tools'
/// pages: the control plane's handlers of `/api/tools/*`, and the reader of vercel.json, whose report one of them hands
/// on as it is. Every other file in `docs/` is copy whose words the static checks read on every run
/// (`licence_words.rs`): it starts CI and needs no browser.
pub(super) const SITE_INPUTS: [&str; 15] = [
    "web/site/",
    // What the look at the live site asks Chrome with, when it gives no picture (tests/live.mjs).
    "web/dashboard/tests/unanswered.ts",
    "web/dashboard/tests/thread-stacks.ts",
    "specs/features/site/",
    "skills/",
    "docs/quick-start.md",
    "docs/guide.md",
    "docs/self-hosting.md",
    "README.md",
    ".github/deploy/Caddyfile",
    "docs/openapi.json",
    "bins/cli/src/site_tools.txt",
    // cron.rs, cron_answers.json and their tests.
    "crates/domain/src/cron",
    "bins/control-plane/src/http/tools/",
    "crates/adapters/config-vercel/",
];
/// Inputs of the app SDK's gate (decision 0105) beyond what every web package shares: the package, and the list of
/// operations its routes are held to.
pub(super) const APP_SDK_INPUTS: [&str; 2] = ["web/app-sdk/", "web/sdk/src/operations.ts"];
/// Inputs of the dashboard's gate (decision 0042) beyond what every web package shares: its packages and
/// scenarios, and what its browser features run against (the control plane's HTTP layer, where sessions and the
/// dashboard's files are served; the contract; the GitHub stand-in they sign in through, the Hetzner one they
/// make servers in, the Vercel one they import from, the S3 one they connect a bucket at, the DNS one their custom
/// domains are checked against, the Stripe one they pay through and the SMTP one their alerts' confirmation links are
/// mailed through).
pub(super) const DASHBOARD_INPUTS: [&str; 13] = [
    "web/sdk/",
    "web/ui/",
    "web/dashboard/",
    "specs/features/dashboard/",
    "bins/control-plane/src/http/",
    "crates/contracts/",
    // github.mjs and the modules it imports (github-app.mjs, github-prs.mjs).
    "tools/e2e/github",
    "tools/e2e/cloud.mjs",
    "tools/e2e/vercel.mjs",
    "tools/e2e/s3.mjs",
    "tools/e2e/smtp.mjs",
    "tools/e2e/dns.mjs",
    // stripe.mjs and the module it imports (stripe-invoices.mjs).
    "tools/e2e/stripe",
];

/// Whether a change to `file` alone runs the web gate with these `inputs`.
pub(super) fn reached(file: &str, inputs: &[&str]) -> bool {
    inputs.iter().chain(&WEB_SHARED).any(|input| file.starts_with(input))
}
