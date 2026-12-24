use std::collections::BTreeSet;
use std::path::Path;

use super::*;
use crate::affected::plan_for;
use crate::metadata::workspace_packages;

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// What `cargo xtask plan` prints for a change to `files` in this very workspace.
fn planned(files: &[&str]) -> std::collections::BTreeMap<&'static str, String> {
    let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
    let plan = plan_for(&files, &workspace_packages(&root()).unwrap());
    outputs(&root(), &plan, false).unwrap().into_iter().collect()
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
        assert!(run(&root(), Mode::Ci, &Plan::EVERYTHING, leg, half).is_err(), "{}", leg.name());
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
    let packages = workspace_packages(&root()).unwrap();
    for files in [&["Cargo.lock"][..], &["crates/domain/src/lib.rs"], &["crates/adapters/runc/src/lib.rs"]] {
        let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
        let plan = plan_for(&files, &packages);
        let floors = crate::coverage::names(&root(), &plan.measure).unwrap();
        let rust = split_off(&plan.rust, &floors);
        let said: BTreeSet<_> = outputs(&root(), &plan, false).unwrap().into_iter().collect();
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

#[test]
fn prints_every_output_ci_reads_by_its_name() {
    let said: Vec<&str> =
        outputs(&root(), &Plan::EVERYTHING, false).unwrap().into_iter().map(|(name, _)| name).collect();
    assert_eq!(said, OUTPUTS);
}

#[test]
fn says_whether_the_changes_own_tests_are_shaken_whatever_else_runs() {
    for shaken in [true, false] {
        let said = outputs(&root(), &Plan::EVERYTHING, shaken).unwrap();
        assert!(said.contains(&("shake", shaken.to_string())), "{said:?}");
    }
}

#[test]
fn a_plan_with_no_base_runs_every_leg() {
    let said = outputs(&root(), &Plan::EVERYTHING, false).unwrap();
    for leg in ["rust", "coverage", "site", "dashboard", "node", "semgrep", "coverage_containers"] {
        assert!(said.contains(&(leg, "true".to_owned())), "{leg}: {said:?}");
    }
    // Coverage of every gated crate runs those tests, so no leg runs them again.
    assert!(said.contains(&("containers", "false".to_owned())), "{said:?}");
}

/// Taken out again before the review: it is here for CI to be seen red once.
#[test]
fn races_two_times() {
    let (done, answer) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let sum = (0..3_000_000_u64).fold(0, |sum: u64, n| std::hint::black_box(sum.wrapping_mul(31) ^ n));
        done.send(sum).unwrap();
    });
    let answered = answer.recv_timeout(std::time::Duration::from_millis(150));
    assert!(answered.is_ok(), "the work took longer than the wait for it");
}
