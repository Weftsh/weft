//! What a change affects, so CI runs only that. Conservative by design: anything it cannot place exactly
//! (a global input, an unknown base commit) means everything runs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use crate::Result;
use crate::coverage::Measure;
use crate::metadata::Package;
use crate::semgrep::Lint;
use crate::site::Pages;
use crate::specs::Specs;

/// The workflow that runs the gates. GitHub's other workflows (the heavy suites, releases, the CLA check) run on
/// their own: the static checks read them, and a few tests do (`READ_BY_TESTS`).
const CI_WORKFLOW: &str = ".github/workflows/ci.yml";
/// Files whose change can alter how every crate builds, lints or is checked: these force a full run.
const GLOBAL_FILES: [&str; 4] = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rustfmt.toml"];
const GLOBAL_DIRS: [&str; 4] = [".cargo/", ".unslop/", CI_WORKFLOW, "xtask/"];
/// What only the static checks and the rule pack read, both of which every run starts with on every file: a change to
/// a rule runs xtask's own tests, which hold each rule to what broke it, and no crate's, which it cannot move. Before,
/// a new rule cost a full run, which is a reason not to write one (decision 0215).
const RULES_ALONE: [&str; 27] = [
    ".unslop/ast-grep/",
    ".unslop/sgconfig.yml",
    ".unslop/requirements.txt",
    "xtask/build.rs",
    "xtask/src/astro_css",
    "xtask/src/changelog",
    "xtask/src/cursor_paths",
    "xtask/src/deploy_scripts",
    "xtask/src/licence_words",
    "xtask/src/map.rs",
    "xtask/src/migrations",
    "xtask/src/orphan_kills",
    "xtask/src/posthog",
    "xtask/src/public_leaks",
    "xtask/src/rule_pack",
    "xtask/src/scan",
    "xtask/src/secret_shapes",
    "xtask/src/security",
    "xtask/src/site_cli",
    "xtask/src/site_copy",
    "xtask/src/site_prose",
    "xtask/src/team_sql",
    "xtask/src/tool_hosts",
    "xtask/src/tools_",
    "xtask/src/upgrade_wiring",
    "xtask/src/web_graph",
    "xtask/src/workflows",
];
/// The parts of xtask that run the web gates and nothing else (the dashboard's static rules among them): a change to
/// one changes how those gates run and nothing a Rust test sees, so it is not a global input, and runs xtask's own
/// tests and the web gates it reaches.
const RUNS_WEB_GATES_ONLY: [&str; 5] = [
    "xtask/src/site.rs",
    "xtask/src/dashboard.rs",
    "xtask/src/app_sdk.rs",
    "xtask/src/web_rules.rs",
    "xtask/src/web_lint.rs",
];
/// What decides how every gate runs, the TLA+ one included; the other global inputs are Rust's alone.
const HOW_GATES_RUN: [&str; 2] = [CI_WORKFLOW, "xtask/"];
/// How TLC checks a model: its release, its JVM's flags, and what counts as a model holding or a must-fail config
/// breaking. A model's answer depends on this, its own files and nothing else.
const HOW_TLC_CHECKS: &str = "tools/check-specs.sh";
/// The model TLC checks, with its must-fail configs, when how the gates run changed but how TLC checks did not:
/// proof that it still starts and judges on the runner, where every other model would give the answer it gave.
pub(crate) const TLC_SMOKE: &str = "CloudLimit";

/// What every web package shares, and how the web gates run (the workflow, and the part of xtask that runs them,
/// not its fuzz, mutants or coverage commands): inputs of every web gate.
const WEB_SHARED: [&str; 13] = [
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
];
/// Inputs of ESLint and Prettier (decision 0128) beyond what every web package shares: everything they read is in
/// `web/`, their configuration with it, and the xtask code that runs them alone.
const WEB_LINT_INPUTS: [&str; 2] = ["web/", "xtask/src/web_lint.rs"];
/// Inputs of the marketing site's gate beyond what every web package shares: the site, its scenarios, the agent skill
/// it serves, the guides it renders at /docs (decision 0104), and production's Caddyfile, whose redirects its server
/// reads. Every other file in `docs/` is copy whose words the static checks read on every run (`licence_words.rs`): it
/// starts CI and needs no browser.
const SITE_INPUTS: [&str; 7] = [
    "web/site/",
    "specs/features/site/",
    "skills/",
    "docs/guide.md",
    "docs/self-hosting.md",
    "README.md",
    ".github/deploy/Caddyfile",
];
/// Inputs of the app SDK's gate (decision 0105) beyond what every web package shares: the package, and the list of
/// operations its routes are held to.
const APP_SDK_INPUTS: [&str; 2] = ["web/app-sdk/", "web/sdk/src/operations.ts"];
/// Inputs of the dashboard's gate (decision 0042) beyond what every web package shares: its packages and
/// scenarios, and what its browser features run against (the control plane's HTTP layer, where sessions and the
/// dashboard's files are served; the contract; the GitHub stand-in they sign in through, the Hetzner one they
/// make servers in, the Vercel one they import from, the S3 one they connect a bucket at and the SMTP one their
/// alerts' confirmation links are mailed through).
const DASHBOARD_INPUTS: [&str; 11] = [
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
];

/// Directories some crate reads (at compile time or when it runs) without them being inside the crate.
const READ_BY: [(&str, &str); 13] = [
    ("specs/tla/", "weft-domain"),
    ("specs/features/", "weft-features"),
    ("skills/", "weft-cli"),
    ("skills/weft/platform.schema.json", "weft-adapter-config-vercel"),
    ("skills/weft/vercel-json-keys.json", "weft-adapter-config-vercel"),
    ("install/", "weft-cli"),
    ("web/sdk/src/operations.ts", "weft-contracts"),
    ("docs/openapi.json", "weft-contracts"),
    // Marketing /marketplace is held to the domain catalog (decision 0208).
    ("web/site/src/data/marketplace-catalog.json", "weft-contracts"),
    // The app SDK's scenarios run an app with the package's own files beside it.
    ("web/app-sdk/src/", "weft-features"),
    // The upgrade scenario's steps are the ones the upgrade test says hold (decision 0116).
    ("tools/upgrade-test.sh", "weft-features"),
    // And the load scenario's, the ones the load test says hold (decision 0118).
    ("tools/load-test.sh", "weft-features"),
    // Its seeds test holds cargo-fuzz's shell to the same targets (decision 0117).
    ("fuzz/", "weft-fuzz"),
];

/// Files only a crate's own tests read: that crate is tested, and nothing that depends on it.
const READ_BY_TESTS: [(&str, &str); 13] = [
    // `weft install`'s tests hold the script to what a release publishes, and to the heavy suites that try it.
    (".github/workflows/release.yml", "weft-cli"),
    (".github/workflows/heavy.yml", "weft-cli"),
    // Its seeds test holds the heavy suites' list of fuzz targets to the ones there are.
    (".github/workflows/heavy.yml", "weft-fuzz"),
    // xtask's run what a workflow or a deploy runs, against stand-ins.
    (".github/", "xtask"),
    ("tools/ci-wait.sh", "xtask"),
    ("tools/factory-check.sh", "xtask"),
    ("tools/lib/", "xtask"),
    ("tools/factory/", "xtask"),
    // They run the walk's tests, for no workflow of a change walks (decision 0237); needs.sh there reads the last two.
    ("tools/walk.sh", "xtask"),
    ("tools/walk/", "xtask"),
    ("tools/e2e/stripe", "xtask"),
    ("crates/adapters/runc/src/network_version.rs", "xtask"),
    ("crates/application/src/install_pasta_keepalive.rs", "xtask"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Scope {
    Everything,
    /// Every package but these (a laptop without what their tests need).
    AllBut(BTreeSet<String>),
    /// Only these packages (possibly none).
    Packages(BTreeSet<String>),
}

impl Scope {
    /// The same scope without `name`.
    pub(crate) fn without(&self, name: &str) -> Self {
        self.without_all(&BTreeSet::from([name.to_owned()]))
    }

    /// The same scope without any of `gone`.
    pub(crate) fn without_all(&self, gone: &BTreeSet<String>) -> Self {
        match self {
            Self::Everything if gone.is_empty() => Self::Everything,
            Self::Everything => Self::AllBut(gone.clone()),
            Self::AllBut(names) => Self::AllBut(names.union(gone).cloned().collect()),
            Self::Packages(names) => Self::Packages(names.difference(gone).cloned().collect()),
        }
    }

    /// Whether no crate is in it.
    pub(crate) fn is_empty(&self) -> bool {
        matches!(self, Self::Packages(names) if names.is_empty())
    }

    /// Whether `name`'s tests are in it.
    pub(crate) fn has(&self, name: &str) -> bool {
        match self {
            Self::Everything => true,
            Self::AllBut(names) => !names.contains(name),
            Self::Packages(names) => names.contains(name),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    /// Which crates clippy and the tests run on.
    pub(crate) rust: Scope,
    /// Which TLA+ models TLC checks.
    pub(crate) specs: Specs,
    /// Whether cargo-deny runs.
    pub(crate) deny: bool,
    /// Whether the marketing site's gate runs (build, browser tests), and the pages Lighthouse judges.
    pub(crate) site: Option<Pages>,
    /// Whether the dashboard's gate runs (the SDK's tests and types; decision 0042).
    pub(crate) dashboard: bool,
    /// Whether the app SDK's gate runs (its types, tests and what npm would be given; decision 0105).
    pub(crate) app_sdk: bool,
    /// Whether ESLint and Prettier read the web packages (decision 0128).
    pub(crate) web_lint: bool,
    /// Which gated crates the coverage gate measures (decision 0113).
    pub(crate) measure: Measure,
    /// What Semgrep reads (decision 0119).
    pub(crate) semgrep: Lint,
}

impl Plan {
    pub(crate) const EVERYTHING: Self = Self {
        rust: Scope::Everything,
        specs: Specs::All,
        deny: true,
        site: Some(Pages::Every),
        dashboard: true,
        app_sdk: true,
        web_lint: true,
        measure: Measure::Every,
        semgrep: Lint::Everything,
    };

    /// How many minutes the rust CI gates step may take on `ubuntu-latest` (decision 0208): eighteen when it runs
    /// crate tests (coverage may follow), fourteen otherwise. Run 50892613474 finished every gate in 11m56s and was
    /// killed 4s later at a twelve-minute step cap; eighteen leaves real headroom, and the `rust` job timeout stays
    /// at least five minutes above this (checkout, toolchain, caches). Larger runners (`WEFT_LINUX_RUNNER`) share the
    /// same budgets and finish sooner, so they keep proportional headroom. Browser legs have their own job timeouts.
    pub(crate) fn gate_minutes(&self) -> u8 {
        if self.rust.is_empty() { 14 } else { 18 }
    }
}

/// The files that differ between `base` and the working tree (committed or not, new files included), or
/// `None` if `base` is not a commit this clone has.
pub(crate) fn changed_files(root: &Path, base: &str) -> Result<Option<Vec<String>>> {
    let known = Command::new("git")
        .args(["cat-file", "-e", &format!("{base}^{{commit}}")])
        .current_dir(root)
        .output()?;
    if !known.status.success() {
        return Ok(None);
    }
    // A file moved from one crate to another is named at both places: with renames found, git names the new one alone,
    // and the crate it left went untested. `-z`: git quotes a name with a byte outside ASCII in its lines.
    let mut files = git_names(root, &["diff", "--name-only", "--no-renames", "-z", base])?;
    files.extend(git_names(root, &["ls-files", "--others", "--exclude-standard", "-z"])?);
    files.sort();
    files.dedup();
    Ok(Some(files))
}

/// The file names a git command that takes `-z` lists.
fn git_names(root: &Path, args: &[&str]) -> Result<Vec<String>> {
    let output = Command::new("git").args(args).current_dir(root).output()?;
    if !output.status.success() {
        return Err(
            format!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&output.stderr)).into()
        );
    }
    Ok(output
        .stdout
        .split(|b| *b == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect())
}

/// The plan for what changed since `base`; everything, with no base or one this clone does not have.
pub(crate) fn plan_since(root: &Path, base: Option<&str>) -> Result<Plan> {
    let changed = match base {
        Some(base) => changed_files(root, base)?,
        None => None,
    };
    Ok(match changed {
        Some(files) => plan_for(&files, &crate::metadata::workspace_packages(root)?),
        None => Plan::EVERYTHING,
    })
}

pub(crate) fn plan_for(changed: &[String], packages: &[Package]) -> Plan {
    let a_rule = |file: &str| RULES_ALONE.iter().any(|rule| file.starts_with(rule));
    let global = changed
        .iter()
        .filter(|file| !RUNS_WEB_GATES_ONLY.contains(&file.as_str()) && !a_rule(file))
        .any(|file| {
            GLOBAL_FILES.contains(&file.as_str()) || GLOBAL_DIRS.iter().any(|dir| file.starts_with(dir))
        });
    // The web gates build with Node, not Cargo: a Rust-wide input leaves them alone.
    let reaches = |inputs: &[&str]| {
        changed.iter().any(|file| inputs.iter().chain(&WEB_SHARED).any(|dir| file.starts_with(dir)))
    };
    let to_site: Vec<&String> = changed
        .iter()
        .filter(|file| SITE_INPUTS.iter().chain(&WEB_SHARED).any(|dir| file.starts_with(dir)))
        .collect();
    let site = (!to_site.is_empty()).then(|| Pages::of(to_site));
    let (dashboard, app_sdk, web_lint) =
        (reaches(&DASHBOARD_INPUTS), reaches(&APP_SDK_INPUTS), reaches(&WEB_LINT_INPUTS));
    // TLC reads the specs and nothing of Rust's: only a change to how it checks them checks every model, and a
    // change to how the gates run checks one more, to show TLC still starts and judges.
    let specs = if changed.iter().any(|file| file == HOW_TLC_CHECKS) {
        Specs::All
    } else if changed
        .iter()
        .any(|file| !a_rule(file) && HOW_GATES_RUN.iter().any(|how| file.starts_with(how)))
    {
        Specs::of(changed).with(TLC_SMOKE)
    } else {
        Specs::of(changed)
    };
    // A crate's coverage moves with its own code and tests: the crates a change has files of are measured.
    let own: BTreeSet<String> =
        changed.iter().filter_map(|file| owner(file, packages)).map(str::to_owned).collect();
    let measure = Measure::Touched(own.clone());
    let semgrep = Lint::of(changed);
    if global {
        return Plan { site, dashboard, app_sdk, web_lint, specs, measure, semgrep, ..Plan::EVERYTHING };
    }
    let mut touched = own;
    for file in changed {
        for (dir, package) in READ_BY {
            if file.starts_with(dir) {
                touched.insert(package.to_owned());
            }
        }
    }
    let mut rust = with_dependents(touched, packages);
    for file in changed {
        let readers = READ_BY_TESTS.iter().filter(|(read, _)| file.starts_with(read));
        rust.extend(readers.map(|(_, package)| (*package).to_owned()));
    }
    Plan {
        rust: Scope::Packages(rust),
        specs,
        deny: changed.iter().any(|f| f.ends_with("Cargo.toml") || f.ends_with("deny.toml")),
        site,
        dashboard,
        app_sdk,
        web_lint,
        measure,
        semgrep,
    }
}

/// The package whose directory holds `file`; the deepest one wins, so nested crates are told apart.
fn owner<'a>(file: &str, packages: &'a [Package]) -> Option<&'a str> {
    packages
        .iter()
        .filter(|p| !p.dir.is_empty() && file.starts_with(&format!("{}/", p.dir)))
        .max_by_key(|p| p.dir.len())
        .map(|p| p.name.as_str())
}

/// `touched` plus every workspace crate that depends on one of them, directly or not, tests included.
fn with_dependents(touched: BTreeSet<String>, packages: &[Package]) -> BTreeSet<String> {
    let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for package in packages {
        for dep in package.dependencies.iter().filter(|d| d.is_path) {
            dependents.entry(dep.name.as_str()).or_default().push(package.name.as_str());
        }
    }
    let mut affected = touched;
    let mut frontier: Vec<String> = affected.iter().cloned().collect();
    while let Some(name) = frontier.pop() {
        for dependent in dependents.get(name.as_str()).into_iter().flatten() {
            if affected.insert((*dependent).to_owned()) {
                frontier.push((*dependent).to_owned());
            }
        }
    }
    affected
}

#[cfg(test)]
#[path = "affected_tests.rs"]
mod tests;
