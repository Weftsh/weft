//! The choice, by what the areas of this tree say they cover.

use super::*;
use crate::own_tree::whole;

/// `Walk::of` reads the areas and `walked.sh`, all in `tools/`, whose changes run these tests, and the packages: a crate
/// that is new, or that needs another one, changes `Cargo.lock`, which runs them too.
fn choose(files: &[&str]) -> Choice {
    let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
    Walk::of(whole()).unwrap().choose(&files)
}

fn areas(files: &[&str]) -> Vec<String> {
    choose(files).areas.into_keys().collect()
}

const CORE: [&str; 5] = ["dashboard", "people", "previews", "shop", "site"];

#[test]
fn billing_walks_the_hosted_plan() {
    assert_eq!(
        areas(&["crates/application/src/billing.rs", "crates/adapters/stripe/src/api.rs"]),
        ["billing"]
    );
}

#[test]
fn a_dashboard_page_walks_the_dashboard_and_what_the_page_is_of() {
    let page = "web/dashboard/src/webhooks.tsx";
    assert_eq!(areas(&[page]), ["buttons", "dashboard", "webhooks"]);
}

#[test]
fn the_routers_firewall_walks_the_firewall() {
    let files = ["bins/router/src/firewall.rs", "bins/router/src/firewall_tests.rs"];
    let choice = choose(&files);
    assert_eq!(choice.areas.keys().collect::<Vec<_>>(), ["firewall"]);
    assert_eq!(choice.aside, ["bins/router/src/firewall_tests.rs"]);
}

#[test]
fn docs_alone_walk_nothing_and_that_is_said() {
    let choice =
        choose(&["docs/guide.md", "README.md", "docs/decisions/0237-a-release-ships-what-was-walked.md"]);
    assert!(choice.areas.is_empty(), "{choice:?}");
    let said = choice.told("origin/main", 47);
    assert!(said.starts_with("no area of the walk: nothing changed since origin/main"), "{said}");
    assert!(
        said.contains("walked by none, being of no program or screen: docs/guide.md, README.md"),
        "{said}"
    );
}

#[test]
fn nor_do_tests_specs_checks_and_recordings() {
    let files = [
        "crates/features/src/steps/billing.rs",
        "crates/domain/src/lifecycle_conformance.rs",
        "web/dashboard/tests/steps/clouds.ts",
        "web/dashboard/src/kept-list.test.ts",
        "specs/features/billing.feature",
        "xtask/src/gates.rs",
        "tools/walk/recorded/shop.txt",
        "tools/walk/calls.test.mjs",
        ".github/workflows/ci.yml",
    ];
    assert!(areas(&files).is_empty(), "{:?}", choose(&files));
}

#[test]
fn a_change_to_several_walks_each_and_says_for_which_files() {
    let files =
        ["crates/domain/src/billing.rs", "bins/router/src/firewall.rs", "web/site/src/pages/pricing.astro"];
    let choice = choose(&files);
    assert_eq!(choice.areas.keys().collect::<Vec<_>>(), ["billing", "firewall", "website"]);
    let said = choice.told("origin/main", 47);
    assert!(said.starts_with("3 of 47 areas of the walk, for what changed since origin/main:\n"), "{said}");
    assert!(said.contains("\n  firewall: bins/router/src/firewall.rs\n"), "{said}");
}

/// Of a program, compiled into one from outside its crate, shared by the screens, and of a kind nobody thought of.
#[test]
fn what_may_ship_and_no_area_covers_is_named_and_walks_the_core() {
    let compiled_in = "skills/weft/vercel-json-keys.json";
    let mut walk = Walk::of(whole()).unwrap();
    for area in &mut walk.areas {
        area.covers.retain(|path| path != compiled_in && !path.starts_with("web/"));
    }
    for file in [
        "crates/domain/src/ids.rs",
        compiled_in,
        "web/ui/src/card.tsx",
        "web/sdk/src/client.ts",
        "Cargo.lock",
        "new/a",
    ] {
        let choice = walk.choose(&[file.to_owned()]);
        assert_eq!(choice.areas.keys().collect::<Vec<_>>(), CORE, "{file}");
        let said = choice.told("origin/main", 47);
        assert!(said.contains(&format!("no area covers {file}\n")), "{said}");
    }
}

#[test]
fn the_walks_own_files_walk_the_core_and_an_areas_its_area() {
    assert_eq!(areas(&["tools/walk/areas/env.mjs"]), ["env"]);
    for file in ["tools/walk.sh", "tools/walk/lib.mjs", "tools/e2e/up.sh"] {
        assert_eq!(areas(&[file]), CORE, "{file}");
    }
    let stripe = areas(&["tools/e2e/stripe.mjs"]);
    assert_eq!(stripe, ["billing", "dashboard", "people", "previews", "shop", "site"]);
}

#[test]
fn an_area_that_was_removed_is_not_walked() {
    assert_eq!(areas(&["tools/walk/areas/gone.mjs"]), CORE);
}

#[test]
fn a_clone_with_nothing_to_compare_with_walks_every_area_and_says_why() {
    let walk = Walk::of(whole()).unwrap();
    let (areas, said) = walk.asked(None, "origin/main");
    assert_eq!(areas.len(), walk.areas.len());
    assert!(
        areas.len() > CORE.len() && said.starts_with("every area: this clone has no origin/main"),
        "{said}"
    );
}
