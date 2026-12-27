//! CI's legs (decisions 0208 and 0215): which gates each runner of a CI run carries out, side by side, and what each
//! leg asks of the runner. A laptop runs every gate one after the other (`Leg::All`). The required `gates` job of
//! `.github/workflows/ci.yml` judges them all, by what `cargo xtask plan` said would run.

use std::path::Path;
use std::time::{Instant, SystemTime};

use crate::Result;
use crate::affected::{Plan, Scope};
use crate::background::Background;
use crate::gates::{self, Mode, step};
use crate::shake::Wanted;
use crate::specs::Specs;
use crate::{
    app_sdk, containers, coverage, dashboard, layout, rule_pack, rust_tests, semgrep, site, tlc, web_lint,
};

/// Which gates a `ci` / `affected` / `gates` run carries out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leg {
    /// Every gate, in order (local `gates` / `affected`, and CI without `--leg`).
    All,
    /// Every gate that runs no Rust test and no page of ours: format, static checks, the rule pack, Semgrep, clippy, the
    /// web lint and the walk's browser tests, unused dependencies, cargo-deny, TLC on the models a change reaches, the
    /// app SDK.
    Lint,
    /// Every TLA+ model, when how TLC checks them changed: too many for the lint leg (#1377).
    Specs,
    /// The crates' tests, but for those that make containers and those coverage measures.
    Rust,
    /// The tests that make real containers, as root.
    Containers,
    /// The gated crates a change has files of: their tests, measured.
    Coverage,
    /// The marketing site's Playwright and Lighthouse gate.
    Site,
    /// The dashboard's Playwright gate.
    Dashboard,
}

impl Leg {
    const NAMED: [(&str, Self); 8] = [
        ("all", Self::All),
        ("lint", Self::Lint),
        ("rust", Self::Rust),
        ("containers", Self::Containers),
        ("coverage", Self::Coverage),
        ("specs", Self::Specs),
        ("site", Self::Site),
        ("dashboard", Self::Dashboard),
    ];

    pub(crate) fn parse(name: &str) -> Result<Self> {
        Self::NAMED.iter().find(|(known, _)| *known == name).map(|(_, leg)| *leg).ok_or_else(|| {
            let known: Vec<&str> = Self::NAMED.iter().map(|(name, _)| *name).collect();
            format!("unknown --leg {name:?}: want one of {}", known.join(", ")).into()
        })
    }

    fn name(self) -> &'static str {
        Self::NAMED.iter().find(|(_, leg)| *leg == self).map_or("all", |(name, _)| name)
    }
}

/// One of the equal parts a leg's tests are split into, each on a runner of its own: `2/3` is the second of three.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Part {
    nth: u8,
    of: u8,
}

impl Part {
    pub(crate) const WHOLE: Self = Self { nth: 1, of: 1 };

    pub(crate) fn parse(text: &str) -> Result<Self> {
        let parsed = text.split_once('/').and_then(|(nth, of)| Some((nth.parse().ok()?, of.parse().ok()?)));
        match parsed {
            Some((nth, of)) if (1..=of).contains(&nth) => Ok(Self { nth, of }),
            _ => Err(format!("--part {text:?}: want one like 1/2").into()),
        }
    }

    /// Every part of a leg split in `of`.
    pub(crate) fn all(of: u8) -> Vec<Self> {
        (1..=of).map(|nth| Self { nth, of }).collect()
    }

    /// This part's own of `whole`, dealt out one by one, so that neighbours fall in different parts.
    pub(crate) fn share<T>(self, whole: Vec<T>) -> Vec<T> {
        whole.into_iter().skip(usize::from(self.nth) - 1).step_by(usize::from(self.of)).collect()
    }
}

impl std::fmt::Display for Part {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.nth, self.of)
    }
}

/// Runs the gates of `plan` that `leg` owns, or the `part` of them.
pub(crate) fn run(root: &Path, mode: Mode, plan: &Plan, leg: Leg, part: Part) -> Result {
    let started = Instant::now();
    if part != Part::WHOLE && !matches!(leg, Leg::Rust | Leg::Specs | Leg::Dashboard) {
        return Err(format!("the {} leg is not split: only rust, specs and dashboard are", leg.name()).into());
    }
    match leg {
        Leg::All => all(root, mode, plan)?,
        Leg::Lint => {
            let beside = first(root, mode, plan)?;
            last(root, mode, plan, plan.specs.beside_lint(), beside)?;
        }
        Leg::Specs => step("TLA+ specs", || tlc::check(root, mode, &plan.specs, part))?,
        Leg::Rust => {
            let scope = split_off(&plan.rust, &coverage::names(root, &plan.measure)?);
            step("tests", || rust_tests::part(root, &scope, mode, part))?;
        }
        Leg::Containers => step("container tests", || rust_tests::containers_alone(root, mode))?,
        Leg::Coverage => measured(root, mode, &coverage::chosen(root, mode, &plan.measure)?)?,
        Leg::Site => marketing_site(root, mode, plan)?,
        // It has no control plane the tests just built: `now` has it build its own.
        Leg::Dashboard => browser_features(root, mode, plan, SystemTime::now(), part)?,
    }
    println!("\nall gates green in {:.1}s", started.elapsed().as_secs_f64());
    Ok(())
}

/// Every gate, one after the other. The first red gate stops the run.
fn all(root: &Path, mode: Mode, plan: &Plan) -> Result {
    let beside = first(root, mode, plan)?;
    // The crates held to a coverage floor run their tests once, measured, in the last gate (decision 0113).
    let floors = coverage::chosen(root, mode, &plan.measure)?;
    let names = floors.iter().map(|c| c.name.clone()).collect();
    let tests_started = SystemTime::now();
    step("tests", || rust_tests::tests(root, &plan.rust.without_all(&names), mode))?;
    last(root, mode, plan, &plan.specs, beside)?;
    // Last of the Rust gates: in CI it builds the workspace's crates again, instrumented.
    measured(root, mode, &floors)?;
    marketing_site(root, mode, plan)?;
    // The tests just built the control plane, which the dashboard's features then run against.
    browser_features(root, mode, plan, tests_started, Part::WHOLE)
}

/// What runs beside other gates until `last` waits for it.
struct Beside {
    semgrep: Option<Background>,
    web_lint: Option<Background>,
}

/// The gates that fail soonest, and the start of those that run beside the rest.
fn first(root: &Path, mode: Mode, plan: &Plan) -> Result<Beside> {
    step("format", || layout::check(root))?;
    step("static checks", || gates::static_checks(root))?;
    step("Rust rule pack", || rule_pack::check(root, mode))?;
    // Beside clippy and what follows it, and waited for after them: seconds of one processor, and in CI the time it
    // takes to install itself, which on its own would cost a run that much (decision 0119).
    let semgrep = if plan.semgrep.runs() {
        step("Semgrep, started", || semgrep::start(root, mode, &plan.semgrep))?
    } else {
        None
    };
    // The same for ESLint and Prettier, whose rule broken or file out of layout then fails before the browsers start.
    let web_lint =
        if plan.web_lint { step("web lint, started", || web_lint::start(root, mode))? } else { None };
    step("clippy", || gates::clippy(root, &plan.rust))?;
    // On every run: a dependency goes unused when code stops using it as often as when a manifest changes.
    step("unused dependencies", || gates::machete(root, mode))?;
    Ok(Beside { semgrep, web_lint })
}

/// The gates `first` left: what it started, and those that read a manifest, a model (`specs`) or the app SDK.
fn last(root: &Path, mode: Mode, plan: &Plan, specs: &Specs, beside: Beside) -> Result {
    if beside.semgrep.is_some() {
        step("Semgrep", || semgrep::finish(beside.semgrep))?;
    }
    if beside.web_lint.is_some() {
        step("web lint", || web_lint::finish(beside.web_lint))?;
        step("the walk's browser tests", || web_lint::browser_tests(root, mode))?;
    }
    if plan.deny {
        step("licences, advisories, bans", || gates::deny(root, mode))?;
    }
    // With the machine to itself: beside the browser features, TLC slowed them 2.3 times on CI's runner.
    if specs.runs() {
        step("TLA+ specs", || tlc::check(root, mode, specs, Part::WHOLE))?;
    }
    if plan.app_sdk {
        step("app SDK", || app_sdk::gate(root, mode))?;
    }
    Ok(())
}

fn measured(root: &Path, mode: Mode, crates: &[coverage::Gated]) -> Result {
    if crates.is_empty() {
        return Ok(());
    }
    step("coverage", || coverage::gate(root, mode, crates))
}

fn marketing_site(root: &Path, mode: Mode, plan: &Plan) -> Result {
    match &plan.site {
        Some(pages) => step("marketing site", || site::gate(root, mode, pages)),
        None => Ok(()),
    }
}

fn browser_features(root: &Path, mode: Mode, plan: &Plan, tests_started: SystemTime, part: Part) -> Result {
    if !plan.dashboard {
        return Ok(());
    }
    step("dashboard", || dashboard::gate(root, mode, tests_started, part))
}

/// The crates the rust leg tests: `scope` but for those coverage measures (`floors`) and the one whose tests make
/// containers, each of which has a leg of its own.
fn split_off(scope: &Scope, floors: &std::collections::BTreeSet<String>) -> Scope {
    scope.without_all(floors).without(containers::CRATE)
}

/// The names of what `cargo xtask plan` prints, which ci.yml's plan job declares (`workflows_ci.rs` holds it to them).
pub(crate) const OUTPUTS: [&str; 15] = [
    "rust",
    "shake",
    "shake_dashboard",
    "containers",
    "coverage",
    "specs",
    "site",
    "dashboard",
    "rust_parts",
    "specs_parts",
    "dashboard_parts",
    "rust_minutes",
    "node",
    "semgrep",
    "coverage_containers",
];

/// What `cargo xtask plan` prints, `name=value` a line, for ci.yml to take as the outputs of its `plan` job: which legs
/// run, in how many parts, and what each installs. `shaken` is what `shake::wanted` said. One command, so a plan that
/// fails leaves no output behind for a leg to read as `false`.
pub(crate) fn outputs(root: &Path, plan: &Plan, shaken: Wanted) -> Result<Vec<(&'static str, String)>> {
    let floors = coverage::names(root, &plan.measure)?;
    let rust = split_off(&plan.rust, &floors);
    let touched = |name: &str| plan.rust.has(name);
    let alone = |name: &str| touched(name) && !floors.contains(name);
    Ok(vec![
        ("rust", (!rust.is_empty()).to_string()),
        ("shake", shaken.here.to_string()),
        ("shake_dashboard", shaken.dashboard.to_string()),
        ("containers", alone(containers::CRATE).to_string()),
        ("coverage", (!floors.is_empty()).to_string()),
        ("specs", plan.specs.in_their_own_leg().to_string()),
        ("site", plan.site.is_some().to_string()),
        ("dashboard", plan.dashboard.to_string()),
        ("rust_parts", listed(rust_parts(&rust))),
        ("specs_parts", listed(tlc::parts(root)?)),
        ("dashboard_parts", listed(DASHBOARD_PARTS)),
        ("rust_minutes", plan.gate_minutes().to_string()),
        // What the lint leg installs.
        ("node", (plan.web_lint || plan.app_sdk).to_string()),
        ("semgrep", plan.semgrep.runs().to_string()),
        // What the coverage leg installs, when it measures the crate whose tests make containers.
        ("coverage_containers", floors.contains(containers::CRATE).to_string()),
    ])
}

/// How many runners the dashboard's browser features take, each with three shards of its own.
const DASHBOARD_PARTS: u8 = 2;
/// How many crates a change reaches before its tests are worth a second runner: each part builds every one of them, so
/// a change to a few would wait on the build twice to save seconds.
const WORTH_SPLITTING: usize = 6;

fn rust_parts(scope: &Scope) -> u8 {
    match scope {
        Scope::Packages(names) if names.len() < WORTH_SPLITTING => 1,
        _ => 2,
    }
}

/// `["1/2","2/2"]`, for a job's matrix.
fn listed(parts: u8) -> String {
    let parts: Vec<String> = Part::all(parts).iter().map(|part| format!("{:?}", part.to_string())).collect();
    format!("[{}]", parts.join(","))
}

/// Says what changed and which gates that runs.
pub(crate) fn describe(changed: Option<&[String]>, plan: &Plan, leg: Leg, part: Part) {
    let leg = if part == Part::WHOLE { leg.name().to_owned() } else { format!("{} {part}", leg.name()) };
    let Some(files) = changed else {
        println!("plan: everything (no base commit to compare against); leg {leg}");
        return;
    };
    let rust = match &plan.rust {
        Scope::Everything | Scope::AllBut(_) => "every crate (a global input changed)".to_owned(),
        Scope::Packages(names) if names.is_empty() => "no crate".to_owned(),
        Scope::Packages(names) => names.iter().cloned().collect::<Vec<_>>().join(", "),
    };
    println!("plan: {} changed file(s); clippy and tests on {rust}; leg {leg}", files.len());
    println!(
        "      Semgrep: {}; cargo-deny: {}; TLA+: {}; web lint: {}; app SDK: {}; marketing site: {}; dashboard: {}",
        ran(plan.semgrep.runs()),
        ran(plan.deny),
        ran(plan.specs.runs()),
        ran(plan.web_lint),
        ran(plan.app_sdk),
        ran(plan.site.is_some()),
        ran(plan.dashboard)
    );
}

const fn ran(yes: bool) -> &'static str {
    if yes { "runs" } else { "skipped, inputs unchanged" }
}

#[cfg(test)]
#[path = "legs_tests.rs"]
mod tests;
