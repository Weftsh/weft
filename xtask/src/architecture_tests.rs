use serde_json::json;

use super::*;
use crate::metadata::Dependency;

fn architecture() -> Architecture {
    let json = json!({
        "layers": {
            "domain": { "mayUse": [], "external": ["thiserror"], "devExternal": ["proptest"] },
            "application": { "mayUse": ["domain"], "external": [], "devMayUse": ["adapter"] },
            "adapter": { "mayUse": ["domain"], "external": "*" },
            "bin": { "mayUse": ["domain", "application", "adapter"], "external": "*" },
            "ee": { "mayUse": ["domain", "ee"], "external": "*" }
        },
        "vendors": ["aws-sdk-s3"],
        "crates": {
            "domain": "domain", "app": "application", "s3": "adapter", "fakes": "adapter",
            "server": "bin", "billing": "ee",
            "config-vercel": { "layer": "adapter", "importableBy": ["app"], "reason": "hosts stay behind ConfigSource" }
        }
    });
    Architecture::from_json(&json).unwrap()
}

fn package(name: &str, deps: &[(&str, DepKind, bool)]) -> Package {
    Package {
        name: name.to_owned(),
        description: Some("test".to_owned()),
        dir: format!("crates/{name}"),
        dependencies: deps
            .iter()
            .map(|(dep, kind, is_path)| Dependency {
                name: (*dep).to_owned(),
                kind: *kind,
                is_path: *is_path,
            })
            .collect(),
    }
}

fn members(extra: Vec<Package>) -> Vec<Package> {
    let mut all: Vec<Package> = ["domain", "app", "s3", "fakes", "server", "billing", "config-vercel"]
        .iter()
        .filter(|name| !extra.iter().any(|p| &p.name == *name))
        .map(|name| package(name, &[]))
        .collect();
    all.extend(extra);
    all
}

#[test]
fn passes_a_workspace_that_keeps_its_shape() {
    let workspace = members(vec![
        package("domain", &[("thiserror", DepKind::Normal, false), ("proptest", DepKind::Dev, false)]),
        package("app", &[("domain", DepKind::Normal, true), ("fakes", DepKind::Dev, true)]),
        package("server", &[("app", DepKind::Normal, true), ("tokio", DepKind::Normal, false)]),
    ]);
    assert_eq!(architecture().violations(&workspace), Vec::<String>::new());
}

#[test]
fn refuses_io_crates_in_the_domain() {
    let workspace = members(vec![package("domain", &[("tokio", DepKind::Normal, false)])]);
    let found = architecture().violations(&workspace);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("may not depend on the external crate tokio"));
}

#[test]
fn refuses_an_inner_layer_reaching_outward() {
    let workspace = members(vec![package("app", &[("s3", DepKind::Normal, true)])]);
    let found = architecture().violations(&workspace);
    assert!(found[0].contains("app (application) may not depend on s3 (adapter)"), "{found:?}");
}

#[test]
fn refuses_a_vendor_sdk_outside_adapters_even_where_external_crates_are_open() {
    let workspace = members(vec![package("server", &[("aws-sdk-s3", DepKind::Normal, false)])]);
    let found = architecture().violations(&workspace);
    assert!(found[0].contains("vendor SDKs live only in adapters"), "{found:?}");
}

#[test]
fn refuses_any_public_crate_depending_on_ee() {
    let workspace = members(vec![package("server", &[("billing", DepKind::Normal, true)])]);
    let found = architecture().violations(&workspace);
    assert!(found[0].contains("nothing public may depend on ee/"), "{found:?}");
}

#[test]
fn refuses_a_crate_with_no_declared_layer() {
    let mut workspace = members(vec![]);
    workspace.push(package("stray", &[]));
    let found = architecture().violations(&workspace);
    assert!(found[0].contains("stray is not in architecture.json"), "{found:?}");
}

#[test]
fn allows_dev_only_layers_for_tests_but_not_for_code() {
    let workspace = members(vec![package("app", &[("fakes", DepKind::Normal, true)])]);
    assert_eq!(architecture().violations(&workspace).len(), 1);
}

#[test]
fn keeps_a_closed_crate_out_of_everything_it_does_not_name() {
    let workspace = members(vec![
        package("server", &[("config-vercel", DepKind::Normal, true)]),
        package("app", &[("config-vercel", DepKind::Dev, true), ("fakes", DepKind::Dev, true)]),
    ]);
    let found = architecture().violations(&workspace);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        found[0],
        "server may not depend on config-vercel: only app may (hosts stay behind ConfigSource)"
    );
}
