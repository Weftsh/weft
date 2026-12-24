use super::*;

fn found(areas: &[(&str, &str)], files: &[&str]) -> Vec<String> {
    let areas: Vec<Area> = areas.iter().map(|(name, text)| Area::read(name, text)).collect();
    let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
    problems(&areas, &files.iter().collect::<Vec<_>>())
}

const SHOP: &str = "// A server in production.\n// Core: most apps are one\n// Covers: bins/router/src/forward\n\
                    // Covers: crates/*/src/metrics\nimport { area } from \"../lib.mjs\";\n// Covers: no/path\n";

#[test]
fn reads_what_an_area_says_at_its_top_and_nothing_below() {
    let shop = Area::read("shop", SHOP);
    assert_eq!(shop.covers, ["bins/router/src/forward", "crates/*/src/metrics"]);
    assert_eq!(shop.core.as_deref(), Some("most apps are one"));
    assert_eq!(
        found(&[("shop", SHOP)], &["bins/router/src/forward.rs", "crates/domain/src/metrics.rs"]),
        [""; 0]
    );
}

#[test]
fn a_path_is_a_file_or_folder_and_what_is_named_after_it() {
    for file in ["src/tls.rs", "src/tls_dns.rs", "src/tls/keep.rs", "src/tls-words.ts"] {
        assert!(reaches("src/tls", file), "{file}");
    }
    for file in ["src/tlsa.rs", "src/a/tls.rs", "src", "src/tl.rs"] {
        assert!(!reaches("src/tls", file), "{file}");
    }
    assert!(reaches("crates/*/src/tls", "crates/domain/src/tls_dns.rs"));
    assert!(!reaches("crates/*/src/tls", "crates/adapters/acme/src/tls.rs"), "`*` is one folder");
    assert!(reaches("web/ui/", "web/ui/src/card.tsx") && !reaches("web/ui/", "web/uis/card.tsx"));
    assert!(!reaches("/", ".cargo/config.toml"));
    let both = Area::read("shop", "// Covers: web/{ui,sdk}/src web/site\n");
    assert_eq!(both.covers, ["web/ui/src", "web/sdk/src", "web/site"]);
}

#[test]
fn refuses_an_area_that_names_a_path_that_does_not_exist() {
    let problems =
        found(&[("shop", SHOP)], &["bins/router/src/forwarded.rs", "crates/domain/src/metrics.rs"]);
    let [problem] = problems.as_slice() else { panic!("{problems:?}") };
    assert!(
        problem.starts_with("tools/walk/areas/shop.mjs covers bins/router/src/forward, which does not exist")
    );
}

#[test]
fn refuses_an_area_that_names_none() {
    let none = "// A server in production.\nimport { area } from \"../lib.mjs\";\n";
    let problems =
        found(&[("env", none), ("shop", "// Core: most apps are one\n// Covers: web\n")], &["web/a.ts"]);
    let [problem] = problems.as_slice() else { panic!("{problems:?}") };
    assert!(problem.starts_with("tools/walk/areas/env.mjs names no path it covers"), "{problem}");
}

#[test]
fn refuses_a_core_with_no_reason_and_a_walk_with_no_core() {
    let said = |text| found(&[("shop", text)], &["web/a.ts"]).join("\n");
    assert!(said("// Core:\n// Covers: web\n").contains("shop.mjs says `// Core:` and not why"));
    assert!(said("// Covers: web\n").contains("no area in tools/walk/areas/ says `// Core: <why>`"));
}
