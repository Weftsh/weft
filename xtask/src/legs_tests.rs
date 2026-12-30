use std::collections::BTreeSet;

use super::*;
use crate::affected::plan_for;
use crate::metadata::workspace_packages;
use crate::own_tree::whole;

/// What `cargo xtask plan` prints for a change to `files` in this very workspace. Here and below, that reads three
/// things:
/// - the packages: a crate that is new, or that needs another one, changes `Cargo.lock`, which runs these tests;
/// - `architecture.json`, whose layers say which crates have a coverage floor. No change to it has to run them, as all
///   they ask of it is that the domain and the adapters have one, and that no crate's tests are in two legs.
/// - `specs/tla/`, counted for `specs_parts`: no test here asks how many, so no change to a model has to run them.
fn planned(files: &[&str]) -> std::collections::BTreeMap<&'static str, String> {
    let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
    let plan = plan_for(&files, &workspace_packages(whole()).unwrap());
    outputs(whole(), &plan, Wanted::default()).unwrap().into_iter().collect()
}

#[test]
fn takes_a_part_only_as_one_of_as_many_as_there_are() {
    assert_eq!(Part::parse("2/3").unwrap().to_string(), "2/3");
    for wrong in ["", "3", "0/2", "3/2", "0/0", "1/", "a/b", "-1/2"] {
        assert!(Part::parse(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn every_part_of_a_leg_is_given_to_a_runner() {
    for of in [1, 2, 3] {
        let parts: Vec<String> = Part::all(of).iter().map(ToString::to_string).collect();
        assert_eq!(parts, (1..=of).map(|nth| format!("{nth}/{of}")).collect::<Vec<_>>());
    }
    assert_eq!(listed(2), r#"["1/2","2/2"]"#);
}

#[test]
fn a_leg_that_is_not_split_refuses_a_part_rather_than_run_whole_or_not_at_all() {
    let half = Part::parse("1/2").unwrap();
    for leg in [Leg::All, Leg::Lint, Leg::Containers, Leg::Coverage, Leg::Site] {
        assert!(run(whole(), Mode::Ci, &Plan::EVERYTHING, leg, half).is_err(), "{}", leg.name());
    }
}

#[test]
fn every_leg_is_named_as_it_is_read() {
    for (name, leg) in Leg::NAMED {
        assert_eq!(Leg::parse(name).unwrap(), leg);
        assert_eq!(leg.name(), name);
    }
    assert!(Leg::parse("browser").unwrap_err().to_string().contains("lint, rust, containers"));
}

/// Every crate a plan tests is tested by the rust leg, the containers' or coverage, and by one of them alone.
#[test]
fn no_crates_tests_fall_between_two_legs() {
    let packages = workspace_packages(whole()).unwrap();
    for files in [&["Cargo.lock"][..], &["crates/domain/src/lib.rs"], &["crates/adapters/runc/src/lib.rs"]] {
        let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
        let plan = plan_for(&files, &packages);
        let floors = crate::coverage::names(whole(), &plan.measure).unwrap();
        let rust = split_off(&plan.rust, &floors);
        let said: BTreeSet<_> = outputs(whole(), &plan, Wanted::default()).unwrap().into_iter().collect();
        let containers = said.contains(&("containers", "true".to_owned()));
        for package in &packages {
            let name = package.name.as_str();
            let legs = [rust.has(name), containers && name == containers::CRATE, floors.contains(name)];
            let ran = legs.iter().filter(|ran| **ran).count();
            assert_eq!(ran, usize::from(plan.rust.has(name)), "{name} for {files:?}: {legs:?}");
        }
    }
}

#[test]
fn a_web_change_starts_no_rust_test_and_a_rust_change_no_browser() {
    let web = planned(&["web/dashboard/src/app/page.tsx"]);
    assert_eq!(
        (web["rust"].as_str(), web["containers"].as_str(), web["coverage"].as_str()),
        ("false", "false", "false")
    );
    assert_eq!(
        (web["dashboard"].as_str(), web["site"].as_str(), web["node"].as_str()),
        ("true", "false", "true")
    );
    let domain = planned(&["crates/domain/src/lib.rs"]);
    assert_eq!((domain["rust"].as_str(), domain["coverage"].as_str()), ("true", "true"));
    assert_eq!(
        (domain["dashboard"].as_str(), domain["site"].as_str(), domain["node"].as_str()),
        ("false", "false", "false")
    );
}

#[test]
fn a_change_to_a_few_crates_waits_for_one_build_of_them_and_no_more() {
    assert_eq!(planned(&["bins/router/src/lib.rs"])["rust_parts"], r#"["1/1"]"#);
    assert_eq!(planned(&["Cargo.lock"])["rust_parts"], r#"["1/2","2/2"]"#);
}

/// #1377: they were in the lint leg, whose fifteen minutes they outgrew.
#[test]
fn every_model_has_runners_of_its_own_and_the_models_a_change_reaches_stay_in_lint() {
    let specs = |files: &[&str]| {
        let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
        let plan = plan_for(&files, &workspace_packages(whole()).unwrap());
        let own_leg = outputs(whole(), &plan, Wanted::default()).unwrap().contains(&("specs", "true".into()));
        (own_leg, plan.specs.beside_lint().runs())
    };
    assert_eq!(specs(&["tools/check-specs.sh"]), (true, false));
    assert_eq!(specs(&["tools/check-specs.sh", "specs/tla/CloudLimit.tla"]), (true, false));
    assert_eq!(specs(&["specs/tla/CloudLimit.tla"]), (false, true));
    assert_eq!(specs(&["xtask/src/tlc.rs"]), (false, true));
    assert_eq!(specs(&["crates/domain/src/lib.rs"]), (false, false));
}

#[test]
fn prints_every_output_ci_reads_by_its_name() {
    let said: Vec<&str> = outputs(whole(), &Plan::EVERYTHING, Wanted::default())
        .unwrap()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(said, OUTPUTS);
}

#[test]
fn says_whether_the_changes_own_tests_are_shaken_whatever_else_runs() {
    let (yes, no) = (true, false);
    for (here, dashboard, containers) in [(yes, yes, yes), (yes, no, no), (no, yes, no), (no, no, yes)] {
        let said = outputs(whole(), &Plan::EVERYTHING, Wanted { here, dashboard, containers }).unwrap();
        assert!(said.contains(&("shake", here.to_string())), "{said:?}");
        assert!(said.contains(&("shake_dashboard", dashboard.to_string())), "{said:?}");
        assert!(said.contains(&("shake_containers", containers.to_string())), "{said:?}");
    }
}

#[test]
fn a_plan_with_no_base_runs_every_leg() {
    let said = outputs(whole(), &Plan::EVERYTHING, Wanted::default()).unwrap();
    for leg in ["rust", "coverage", "specs", "site", "dashboard", "node", "semgrep", "coverage_containers"] {
        assert!(said.contains(&(leg, "true".to_owned())), "{leg}: {said:?}");
    }
    // Coverage of every gated crate runs those tests, so no leg runs them again.
    assert!(said.contains(&("containers", "false".to_owned())), "{said:?}");
}
