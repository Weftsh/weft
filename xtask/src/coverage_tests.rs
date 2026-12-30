use serde_json::json;

use super::*;

fn architecture() -> Architecture {
    let json = json!({
        "layers": {
            "domain": { "mayUse": [], "external": [] },
            "ports": { "mayUse": ["domain"], "external": [] },
            "application": { "mayUse": ["domain", "ports"], "external": [] },
            "adapter": { "mayUse": ["domain", "ports"], "external": "*" },
            "fake": { "mayUse": ["domain", "ports"], "external": [] },
            "bin": { "mayUse": ["domain", "ports", "application", "adapter"], "external": "*" }
        },
        "vendors": [],
        "crates": {
            "weft-domain": "domain", "weft-ports": "ports", "weft-application": "application",
            "weft-adapter-fs": "adapter", "weft-adapter-fakes": "fake", "weft-agent": "bin"
        }
    });
    Architecture::from_json(&json).unwrap()
}

fn package(name: &str, dir: &str) -> Package {
    Package { name: name.to_owned(), description: None, dir: dir.to_owned(), dependencies: Vec::new() }
}

fn workspace() -> Vec<Package> {
    vec![
        package("weft-domain", "crates/domain"),
        package("weft-ports", "crates/ports"),
        package("weft-application", "crates/application"),
        package("weft-adapter-fs", "crates/adapters/fs"),
        package("weft-adapter-fakes", "crates/adapters/fakes"),
        package("weft-agent", "bins/agent"),
    ]
}

#[test]
fn holds_the_domain_and_the_application_to_ninety_and_each_adapter_to_seventy_five() {
    let floors: Vec<(String, f64)> =
        gated(&architecture(), &workspace()).into_iter().map(|c| (c.name, c.floor)).collect();
    assert_eq!(
        floors,
        [
            ("weft-domain".to_owned(), 90.0),
            ("weft-application".to_owned(), 90.0),
            ("weft-adapter-fs".to_owned(), 75.0)
        ],
        "the ports, the fakes and the binaries have no floor"
    );
}

/// One file of a cargo-llvm-cov report's summary, as `report --json --summary-only` writes it.
fn file(name: &str, count: u64, covered: u64) -> serde_json::Value {
    json!({ "filename": name, "summary": { "lines": { "count": count, "covered": covered, "percent": 0.0 } } })
}

#[test]
fn counts_each_crates_lines_from_its_own_files_alone() {
    let report = json!({ "data": [{ "files": [
        file("/repo/crates/adapters/fs/src/lib.rs", 100, 80),
        file("/repo/crates/adapters/fs/src/cache.rs", 50, 40),
        // Not this crate's, though their names start the same way.
        file("/repo/crates/adapters/fs-extra/src/lib.rs", 10, 0),
        file("/repo/crates/domain/src/lib.rs", 70, 70),
    ]}]});
    let crates = gated(&architecture(), &workspace());
    let fs: Vec<&Gated> = crates.iter().filter(|c| c.name == "weft-adapter-fs").collect();
    let shares = shares_of(&report, Path::new("/repo"), &fs, &TestFiles::these(&[]));
    assert_eq!(shares.len(), 1);
    assert_eq!((shares[0].lines, shares[0].covered), (150, 120));
    assert!((shares[0].percent() - 80.0).abs() < 1e-9);
}

/// Counted as the crate's own, a stand-in with a branch no test takes lowers its share, and one that is all run lifts it.
#[test]
fn leaves_out_every_file_that_only_tests_build_whatever_it_is_called() {
    let report = json!({ "data": [{ "files": [
        file("/repo/crates/adapters/fs/src/lib.rs", 100, 80),
        file("/repo/crates/adapters/fs/src/lib_tests.rs", 40, 40),
        file("/repo/crates/adapters/fs/src/stand_in.rs", 60, 60),
        file("/repo/crates/adapters/fs/src/ships_tests.rs", 10, 0),
    ]}]});
    let crates = gated(&architecture(), &workspace());
    let fs: Vec<&Gated> = crates.iter().filter(|c| c.name == "weft-adapter-fs").collect();
    let tests =
        TestFiles::these(&["crates/adapters/fs/src/lib_tests.rs", "crates/adapters/fs/src/stand_in.rs"]);
    let shares = shares_of(&report, Path::new("/repo"), &fs, &tests);
    assert_eq!((shares[0].lines, shares[0].covered), (110, 80));
}

#[test]
fn passes_a_crate_at_its_floor_and_names_each_one_under() {
    let share = |name: &str, floor, lines, covered| Share { name: name.to_owned(), floor, lines, covered };
    assert!(verdict(&[share("weft-domain", 90.0, 1000, 900), share("weft-adapter-fs", 75.0, 4, 3)]).is_ok());
    let refused =
        verdict(&[share("weft-domain", 90.0, 1000, 899), share("weft-adapter-fs", 75.0, 4, 2)]).unwrap_err();
    let refused = refused.to_string();
    assert!(refused.contains("weft-domain's own tests run 89.90% of its lines, under the 90%"), "{refused}");
    assert!(refused.contains("weft-adapter-fs's own tests run 50.00%"), "{refused}");
}

#[test]
fn passes_a_crate_with_no_lines_to_count() {
    let empty = Share { name: "weft-adapter-fs".to_owned(), floor: 75.0, lines: 0, covered: 0 };
    assert!(verdict(&[empty]).is_ok());
}
