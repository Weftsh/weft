use super::*;
use crate::metadata::{DepKind, Dependency};

fn package(name: &str, dir: &str, deps: &[(&str, DepKind)]) -> Package {
    Package {
        name: name.to_owned(),
        description: None,
        dir: dir.to_owned(),
        dependencies: deps
            .iter()
            .map(|(dep, kind)| Dependency { name: (*dep).to_owned(), kind: *kind, is_path: true })
            .collect(),
    }
}

/// domain <- ports <- fakes (testkit as a dev-dependency), testkit <- ports, app <- ports (dev: fakes)
fn workspace() -> Vec<Package> {
    vec![
        package("weft-domain", "crates/domain", &[]),
        package("weft-ports", "crates/ports", &[("weft-domain", DepKind::Normal)]),
        package("weft-testkit", "crates/testkit", &[("weft-ports", DepKind::Normal)]),
        package(
            "weft-adapter-fakes",
            "crates/adapters/fakes",
            &[("weft-ports", DepKind::Normal), ("weft-testkit", DepKind::Dev)],
        ),
        package(
            "weft-application",
            "crates/application",
            &[("weft-ports", DepKind::Normal), ("weft-adapter-fakes", DepKind::Dev)],
        ),
        package("xtask", "xtask", &[]),
    ]
}

fn files(list: &[&str]) -> Vec<String> {
    list.iter().map(|f| (*f).to_owned()).collect()
}

fn crates(list: &[&str]) -> Scope {
    Scope::Packages(list.iter().map(|c| (*c).to_owned()).collect())
}

#[test]
fn runs_a_changed_crate_and_everything_that_depends_on_it() {
    let plan = plan_for(&files(&["crates/ports/src/lib.rs"]), &workspace());
    assert_eq!(plan.rust, crates(&["weft-adapter-fakes", "weft-application", "weft-ports", "weft-testkit"]));
    assert!(!plan.specs.runs() && !plan.deny);
}

#[test]
fn reruns_the_tests_that_use_a_changed_test_helper() {
    let plan = plan_for(&files(&["crates/testkit/src/run.rs"]), &workspace());
    assert_eq!(plan.rust, crates(&["weft-adapter-fakes", "weft-application", "weft-testkit"]));
}

#[test]
fn tells_nested_crates_apart() {
    let plan = plan_for(&files(&["crates/adapters/fakes/src/clock.rs"]), &workspace());
    assert_eq!(plan.rust, crates(&["weft-adapter-fakes", "weft-application"]));
}

/// A plan in which no gate runs: each test below says which do.
fn idle() -> Plan {
    Plan {
        rust: crates(&[]),
        specs: Specs::Skip,
        drop_rules: false,
        deny: false,
        site: None,
        dashboard: false,
        app_sdk: false,
        web_lint: false,
        measure: nothing(),
        semgrep: Lint::Files(Vec::new()),
    }
}

#[test]
fn runs_nothing_rust_for_a_docs_or_architecture_change() {
    let plan =
        plan_for(&files(&["docs/decisions/0003-x.md", "architecture.json", "CLAUDE.md"]), &workspace());
    assert_eq!(plan, idle());
}

#[test]
fn reads_every_file_with_semgrep_when_its_rules_change_and_builds_nothing() {
    let plan = plan_for(&files(&[".semgrep/blocking-call-in-async.yml"]), &workspace());
    assert_eq!(plan.semgrep, Lint::Everything);
    assert_eq!(plan.rust, crates(&[]));
    let plan = plan_for(&files(&["bins/router/src/serve.rs", "docs/e2e.md"]), &workspace());
    assert_eq!(plan.semgrep, Lint::Files(files(&["bins/router/src/serve.rs"])));
}

#[test]
fn checks_the_specs_and_their_conformance_test_when_a_spec_changes() {
    let plan = plan_for(&files(&["specs/tla/Lifecycle.tla"]), &workspace());
    assert_eq!(plan.specs, Specs::Touching(BTreeSet::from(["Lifecycle".to_owned()])));
    assert_eq!(
        plan.rust,
        crates(&["weft-adapter-fakes", "weft-application", "weft-domain", "weft-ports", "weft-testkit"])
    );
}

#[test]
fn checks_licences_when_a_crate_manifest_changes() {
    let plan = plan_for(&files(&["crates/domain/Cargo.toml"]), &workspace());
    assert!(plan.deny);
}

#[test]
fn runs_everything_when_a_global_input_changes() {
    for (global, own) in
        [(".github/workflows/ci.yml", nothing()), ("xtask/src/gates.rs", measure(&["xtask"]))]
    {
        let read = Lint::Files(files(&[global]));
        let gates = Plan { specs: smoke(&[]), drop_rules: false, ..Plan::EVERYTHING };
        let every_gate = Plan { measure: own, semgrep: read, ..gates };
        assert_eq!(plan_for(&files(&[global]), &workspace()), every_gate, "{global}");
    }
    // A Rust-wide input runs every Rust gate, but not the web ones, which build with Node, nor TLC, which reads
    // the specs alone.
    for rust_wide in ["Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".unslop/clippy.toml"] {
        let plan = plan_for(&files(&[rust_wide]), &workspace());
        let rust_only = Plan {
            site: None,
            dashboard: false,
            app_sdk: false,
            web_lint: false,
            specs: Specs::Skip,
            drop_rules: false,
            measure: nothing(),
            semgrep: Lint::Files(Vec::new()),
            ..Plan::EVERYTHING
        };
        assert_eq!(plan, rust_only, "{rust_wide}");
    }
}

/// The coverage gate measuring the gated crates among `names`.
fn measure(names: &[&str]) -> Measure {
    Measure::Touched(names.iter().copied().map(str::to_owned).collect())
}

fn nothing() -> Measure {
    measure(&[])
}

#[test]
fn measures_the_coverage_of_the_crates_a_change_has_files_of() {
    let plan =
        plan_for(&files(&["crates/domain/src/lib.rs", "crates/adapters/fakes/src/x.rs"]), &workspace());
    assert_eq!(plan.measure, measure(&["weft-adapter-fakes", "weft-domain"]));
    // A spec the domain's conformance test reads tests the domain again, but moves none of its coverage.
    let plan = plan_for(&files(&["specs/tla/Lifecycle.tla"]), &workspace());
    assert_eq!(plan.measure, nothing());
    // A global input runs every crate's tests, and measures only the crates it has files of.
    let plan = plan_for(&files(&["Cargo.lock", "crates/application/src/lib.rs"]), &workspace());
    assert_eq!((plan.rust, plan.measure), (Scope::Everything, measure(&["weft-application"])));
}

/// The smoke model with `modules`: what TLC checks when how the gates run changed but its own script did not.
fn smoke(modules: &[&str]) -> Specs {
    Specs::Touching(modules.iter().copied().chain([TLC_SMOKE]).map(str::to_owned).collect())
}

#[test]
fn checks_every_model_only_when_how_tlc_checks_them_changes() {
    assert_eq!(plan_for(&files(&["tools/check-specs.sh"]), &workspace()).specs, Specs::All);
    // The rest of how the gates run decides how TLC is started, not what it answers for a model that did not
    // change: one small model, with its must-fail configs, shows it still starts and judges.
    for how in [".github/workflows/ci.yml", "xtask/src/gates.rs", "xtask/src/tlc.rs"] {
        assert_eq!(plan_for(&files(&[how]), &workspace()).specs, smoke(&[]), "{how}");
    }
    let with_a_spec = plan_for(&files(&["xtask/src/tlc.rs", "specs/tla/Lifecycle.tla"]), &workspace());
    assert_eq!(with_a_spec.specs, smoke(&["Lifecycle"]));
    let with_a_spec = plan_for(&files(&["Cargo.lock", "specs/tla/CloudLimitMC.cfg"]), &workspace());
    assert_eq!(with_a_spec.specs, Specs::Touching(BTreeSet::from(["CloudLimitMC".to_owned()])));
}

#[test]
fn tests_the_dropping_of_rules_only_when_it_or_how_tlc_checks_changes() {
    let plan = plan_for(&files(&["tools/drop-rules/drop_rules.py"]), &workspace());
    assert!(plan.drop_rules && !plan.specs.runs(), "no model's answer depends on it");
    assert!(plan_for(&files(&["tools/check-specs.sh"]), &workspace()).drop_rules);
    for other in ["specs/tla/Lifecycle.tla", "xtask/src/tlc.rs", "tools/drop.sh", "Cargo.lock"] {
        assert!(!plan_for(&files(&[other]), &workspace()).drop_rules, "{other}");
    }
}

#[test]
fn runs_only_the_site_gate_when_only_the_site_changes() {
    let plan = plan_for(&files(&["web/site/src/pages/index.astro"]), &workspace());
    assert_eq!(
        plan,
        Plan {
            site: Some(Pages::Every),
            web_lint: true,
            semgrep: Lint::Files(files(&["web/site/src/pages/index.astro"])),
            ..idle()
        }
    );
    // Its scenarios are read by the Rust runner too, which leaves them to Playwright.
    let plan = plan_for(&files(&["specs/features/site/pages.feature"]), &workspace());
    assert!(plan.site.is_some() && !plan.dashboard);
    let plan = plan_for(&files(&["docs/guide.md", "web/site/src/pages/index.astro"]), &workspace());
    assert_eq!(plan.site, Some(Pages::Every), "a change to the site itself can move every page");
}

#[test]
fn runs_only_the_dashboards_gate_when_only_the_dashboard_changes() {
    // `web/dashboard/app/` is the Next app shell: dashboard only. `web/dashboard/src/` is also licence copy the
    // site gate reads (see `checks_the_site_again_for_licence_copy_outside_rendered_guides`).
    for changed in ["web/sdk/src/client.ts", "web/dashboard/app/page.tsx", "web/ui/src/button.tsx"] {
        let plan = plan_for(&files(&[changed]), &workspace());
        let only_dashboard =
            Plan { dashboard: true, web_lint: true, semgrep: Lint::Files(files(&[changed])), ..idle() };
        assert_eq!(plan, only_dashboard, "{changed}");
    }
    // What its browser features run against: the control plane's wire, the contract, the stand-ins.
    for changed in [
        "bins/control-plane/src/http/auth.rs",
        "crates/contracts/src/lib.rs",
        "tools/e2e/github.mjs",
        "tools/e2e/github-app.mjs",
        "tools/e2e/github-prs.mjs",
        "tools/e2e/cloud.mjs",
        "tools/e2e/vercel.mjs",
    ] {
        let plan = plan_for(&files(&[changed]), &workspace());
        assert!(plan.dashboard && plan.site.is_none(), "{changed}");
    }
    let plan = plan_for(&files(&["bins/control-plane/src/autoscale.rs"]), &workspace());
    assert!(!plan.dashboard, "the rest of the control plane is the Rust gates' to check");
    // A dashboard scenario is read by the Rust runner too, which leaves it to Playwright.
    let plan = plan_for(&files(&["specs/features/dashboard/projects.feature"]), &workspace());
    assert!(plan.dashboard && plan.site.is_none());
}

#[test]
fn runs_only_the_tests_that_read_a_workflow_ci_never_runs() {
    let mut packages = workspace();
    packages.push(package("weft-cli", "bins/cli", &[]));
    packages.push(package("weft-fuzz", "crates/fuzz", &[]));
    packages.push(package("weft-features", "crates/features", &[("weft-cli", DepKind::Normal)]));
    // The heavy suites, releases, the CLA check and the clean build's time run on their own. `weft install`'s tests
    // read the first two, the fuzz targets' the first, and xtask's all of them.
    for (elsewhere, tested) in [
        (".github/workflows/heavy.yml", &["weft-cli", "weft-fuzz", "xtask"][..]),
        (".github/workflows/release.yml", &["weft-cli", "xtask"]),
        (".github/workflows/cla.yml", &["xtask"]),
        (".github/workflows/build-time.yml", &["xtask"]),
        (".github/deploy/install.sh", &["xtask"]),
        (".github/deploy/nginx/https-names.map", &["xtask"]),
        (".github/deploy/nginx/http-names.conf", &["xtask"]),
        (".github/actions/walk/action.yml", &["xtask"]),
    ] {
        let plan = plan_for(&files(&[elsewhere]), &packages);
        assert_eq!(plan.rust, crates(tested), "{elsewhere}");
        assert!(plan.site.is_none() && !plan.dashboard && !plan.app_sdk && !plan.deny, "{elsewhere}");
        assert_eq!(plan.specs, Specs::Skip, "{elsewhere}");
    }
}

#[test]
fn checks_the_site_when_the_caddyfile_whose_redirects_it_serves_changes() {
    let plan = plan_for(&files(&[".github/deploy/Caddyfile"]), &workspace());
    assert!(plan.site.is_some() && !plan.dashboard);
}

#[test]
fn lints_the_web_packages_when_anything_in_web_changes_and_for_nothing_else() {
    for in_web in
        ["web/dashboard/src/reveal.tsx", "web/eslint.config.mjs", "web/.prettierrc.json", "web/ui/README.md"]
    {
        assert!(plan_for(&files(&[in_web]), &workspace()).web_lint, "{in_web}");
    }
    // The code that runs them runs them, and no other web gate.
    let plan = plan_for(&files(&["xtask/src/web_lint.rs"]), &workspace());
    assert!(plan.web_lint && plan.site.is_none() && !plan.dashboard && !plan.app_sdk);
    // What the dashboard's browser features run against is outside `web/`, and neither tool reads it.
    for elsewhere in
        ["bins/control-plane/src/http/auth.rs", "specs/features/dashboard/projects.feature", "Cargo.lock"]
    {
        assert!(!plan_for(&files(&[elsewhere]), &workspace()).web_lint, "{elsewhere}");
    }
}

#[test]
fn runs_both_web_gates_when_what_they_share_changes() {
    let plan = plan_for(&files(&["web/pnpm-lock.yaml"]), &workspace());
    assert!(plan.site.is_some() && plan.dashboard && plan.app_sdk);
    // Shared Playwright UI/API helpers (WEF-84) are an input of every web gate.
    let guardrails = plan_for(&files(&["web/guardrails/src/health.ts"]), &workspace());
    assert!(guardrails.site.is_some() && guardrails.dashboard);
}

#[test]
fn runs_the_app_sdks_gate_when_the_package_or_the_operations_it_is_held_to_change() {
    let plan = plan_for(&files(&["web/app-sdk/README.md"]), &workspace());
    let only_app_sdk = Plan { rust: crates(&["weft-cli"]), app_sdk: true, web_lint: true, ..idle() };
    assert_eq!(plan, only_app_sdk);
    let plan = plan_for(&files(&["web/sdk/src/operations.ts"]), &workspace());
    assert!(plan.app_sdk && plan.dashboard && plan.site.is_none());
    let plan = plan_for(&files(&["web/sdk/src/client.ts"]), &workspace());
    assert!(!plan.app_sdk, "the dashboard's client is not the app SDK's");
}

#[test]
fn runs_the_contracts_tests_when_the_openapi_document_changes() {
    let mut packages = workspace();
    packages.push(package("weft-contracts", "crates/contracts", &[("weft-domain", DepKind::Normal)]));
    let plan = plan_for(&files(&["docs/openapi.json"]), &packages);
    assert_eq!(plan.rust, crates(&["weft-contracts"]), "a test holds the document to the contract");
}

#[test]
fn runs_the_contracts_tests_when_the_site_marketplace_catalog_changes() {
    let mut packages = workspace();
    packages.push(package("weft-contracts", "crates/contracts", &[("weft-domain", DepKind::Normal)]));
    let plan = plan_for(&files(&["web/site/src/data/marketplace-catalog.json"]), &packages);
    assert_eq!(plan.rust, crates(&["weft-contracts"]), "a test holds the site catalog to the domain");
}

#[test]
fn runs_the_commands_tests_when_the_site_s_list_of_servers_changes() {
    let mut packages = workspace();
    packages.push(package("weft-cli", "bins/cli", &[]));
    for file in ["web/site/src/data/servers-list.txt", "web/site/src/data/server-hygiene.txt"] {
        let plan = plan_for(&files(&[file]), &packages);
        assert_eq!(plan.rust, crates(&["weft-cli"]), "a test holds {file} to the command");
        assert!(plan.site.is_some(), "{file}");
    }
}

#[test]
fn runs_the_features_when_the_app_sdks_sources_change() {
    let mut packages = workspace();
    packages.push(package("weft-features", "crates/features", &[]));
    let plan = plan_for(&files(&["web/app-sdk/src/blobs.mjs"]), &packages);
    assert_eq!(plan.rust, crates(&["weft-features"]));
    assert!(plan.app_sdk);
}

#[test]
fn runs_the_features_when_a_scenario_changes() {
    let mut packages = workspace();
    packages.push(package("weft-features", "crates/features", &[("weft-application", DepKind::Normal)]));
    let plan = plan_for(&files(&["specs/features/projects.feature"]), &packages);
    assert_eq!(plan.rust, crates(&["weft-features"]));
    let plan = plan_for(&files(&["crates/ports/src/lib.rs"]), &packages);
    let Scope::Packages(names) = plan.rust else { panic!("not a scoped plan") };
    assert!(names.contains("weft-features"), "a change reaches the features through their dependencies");
}

#[test]
fn tests_the_cli_when_the_agent_skill_changes() {
    let mut packages = workspace();
    packages.push(package("weft-cli", "bins/cli", &[]));
    let plan = plan_for(&files(&["skills/weft/SKILL.md"]), &packages);
    assert_eq!(plan.rust, crates(&["weft-cli"]), "the skill is held to the CLI by its tests");
}

#[test]
fn checks_deploys_and_the_site_again_when_the_platform_json_schema_changes() {
    let mut packages = workspace();
    packages.push(package("weft-cli", "bins/cli", &[]));
    packages.push(package("weft-adapter-config-vercel", "crates/adapters/config-vercel", &[]));
    let plan = plan_for(&files(&["skills/weft/platform.schema.json"]), &packages);
    assert_eq!(
        plan.rust,
        crates(&["weft-adapter-config-vercel", "weft-cli"]),
        "every platform.json is checked against it"
    );
    assert_eq!(
        plan.site,
        Some(Pages::Only(BTreeSet::new())),
        "weft.sh serves it as text, which no Lighthouse page reads"
    );
}

#[test]
fn a_laptop_leaves_out_every_crate_it_cannot_test_not_only_the_last() {
    let scope = Scope::Everything.without("weft-adapter-postgres").without("weft-adapter-runc");
    assert!(!scope.has("weft-adapter-postgres") && !scope.has("weft-adapter-runc"));
    assert!(scope.has("weft-domain"));
    let scope = crates(&["weft-domain", "weft-adapter-runc"]).without("weft-adapter-runc");
    assert_eq!(scope, crates(&["weft-domain"]));
}

#[path = "affected_docs_tests.rs"]
mod docs_links;

#[path = "affected_xtask_tests.rs"]
mod xtask_code;

#[path = "affected_web_tests.rs"]
mod web_inputs;
