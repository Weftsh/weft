//! Compile-time vercel.json key catalog and nested walkers for the compatibility checker.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::Notes;

/// Shared key map (`skills/weft/vercel-json-keys.json`), compiled in so the checker cannot drift from
/// the file the catalog tests hold equal to `apply()`.
const CATALOG_JSON: &str = include_str!("../../../../skills/weft/vercel-json-keys.json");

#[derive(Debug)]
pub(super) struct Catalog {
    pub supported: BTreeSet<String>,
    pub mapped: BTreeMap<String, Mapped>,
    pub silent: BTreeSet<String>,
    pub fatal: BTreeMap<String, String>,
    pub nested_function_mapped: BTreeMap<String, Mapped>,
    pub nested_function_supported: BTreeSet<String>,
    pub nested_images_supported: BTreeSet<String>,
    pub nested_images_remote_fields: BTreeSet<String>,
    pub nested_git_supported: BTreeSet<String>,
    pub nested_build_supported: BTreeSet<String>,
}

#[derive(Debug, Clone)]
pub(super) struct Mapped {
    pub message: String,
    pub weft: String,
}

/// Reads the compile-time catalog. Panics only if `skills/weft/vercel-json-keys.json` is broken;
/// `catalog_tests` holds that file equal to `apply()`.
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
pub(super) fn catalog() -> Catalog {
    let raw: Value = serde_json::from_str(CATALOG_JSON).expect("vercel-json-keys.json is valid");
    let at = |path: &[&str]| {
        let mut cur = &raw;
        for key in path {
            cur = &cur[key];
        }
        cur
    };
    let strings = |value: &Value| {
        value
            .as_array()
            .expect("array")
            .iter()
            .map(|v| v.as_str().expect("string").to_owned())
            .collect::<BTreeSet<_>>()
    };
    let mapped = |value: &Value| {
        value
            .as_object()
            .expect("object")
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    Mapped {
                        message: v["message"].as_str().expect("message").to_owned(),
                        weft: v["weft"].as_str().expect("weft").to_owned(),
                    },
                )
            })
            .collect::<BTreeMap<_, _>>()
    };
    Catalog {
        supported: strings(at(&["supported"])),
        mapped: mapped(at(&["mapped"])),
        silent: strings(at(&["silent"])),
        fatal: at(&["fatal"])
            .as_object()
            .expect("fatal")
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().expect("string").to_owned()))
            .collect(),
        nested_function_mapped: mapped(at(&["nested", "functions", "mapped"])),
        nested_function_supported: strings(at(&["nested", "functions", "supported"])),
        nested_images_supported: strings(at(&["nested", "images", "supported"])),
        nested_images_remote_fields: strings(at(&["nested", "images", "remotePatternFields"])),
        nested_git_supported: strings(at(&["nested", "git", "supported"])),
        nested_build_supported: strings(at(&["nested", "build", "supported"])),
    }
}

/// Notes each setting inside `key`, for the keys that hold some.
pub(super) fn walk_inside(
    catalog: &Catalog,
    key: &str,
    value: &Value,
    supported: &mut Notes,
    mapped: &mut Notes,
    unsupported: &mut Notes,
) {
    match key {
        "functions" => walk_functions(catalog, value, supported, mapped, unsupported),
        "images" => walk_images(catalog, value, supported, unsupported),
        "git" => walk_git(catalog, value, supported, unsupported),
        "build" => walk_build(catalog, value, supported, unsupported),
        _ => {}
    }
}

fn walk_functions(
    catalog: &Catalog,
    value: &Value,
    supported: &mut Notes,
    mapped: &mut Notes,
    unsupported: &mut Notes,
) {
    let Some(object) = value.as_object() else { return };
    for (pattern, settings) in object {
        let Some(settings) = settings.as_object() else {
            unsupported.add(&["functions.", pattern], "not supported by Weft; ignored", None);
            continue;
        };
        for (name, setting) in settings {
            let at = ["functions.", pattern, ".", name];
            if catalog.nested_function_supported.contains(name) {
                if !setting.is_null() {
                    supported.add(&at, "applied as Vercel documents it", None);
                }
            } else if let Some(m) = catalog.nested_function_mapped.get(name) {
                mapped.add(&at, &m.message, Some(&m.weft));
            } else {
                unsupported.add(&at, "not supported by Weft; ignored", None);
            }
        }
    }
}

fn walk_images(catalog: &Catalog, value: &Value, supported: &mut Notes, unsupported: &mut Notes) {
    let Some(object) = value.as_object() else { return };
    for (name, setting) in object {
        let at = ["images.", name];
        if !catalog.nested_images_supported.contains(name) {
            unsupported.add(&at, "not supported by Weft; ignored", None);
            continue;
        }
        supported.add(&at, "applied as Vercel documents it", None);
        if name == "remotePatterns"
            && let Some(patterns) = setting.as_array()
        {
            for (i, pattern) in patterns.iter().enumerate() {
                let Some(pattern) = pattern.as_object() else { continue };
                for key in pattern.keys() {
                    if !catalog.nested_images_remote_fields.contains(key) {
                        let nth = format!("remotePatterns[{i}].");
                        unsupported.add(&["images.", &nth, key], "not supported by Weft; ignored", None);
                    }
                }
            }
        }
    }
}

fn walk_git(catalog: &Catalog, value: &Value, supported: &mut Notes, unsupported: &mut Notes) {
    let Some(object) = value.as_object() else { return };
    for name in object.keys() {
        let at = ["git.", name];
        if catalog.nested_git_supported.contains(name) {
            supported.add(&at, "applied as Vercel documents it", None);
        } else {
            unsupported.add(&at, "not supported by Weft; ignored", None);
        }
    }
}

fn walk_build(catalog: &Catalog, value: &Value, supported: &mut Notes, unsupported: &mut Notes) {
    let Some(object) = value.as_object() else { return };
    for name in object.keys() {
        let at = ["build.", name];
        if catalog.nested_build_supported.contains(name) {
            supported.add(&at, "applied as build-time variables (values are never reported)", None);
        } else {
            unsupported.add(&at, "not supported by Weft; ignored", None);
        }
    }
}
