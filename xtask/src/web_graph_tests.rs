use std::collections::{BTreeMap, BTreeSet};

use super::*;

fn dashboard() -> Declared {
    Declared {
        name: "@weft/dashboard".to_owned(),
        path: "web/dashboard".to_owned(),
        may_use: BTreeSet::from(["@weft/sdk".to_owned()]),
        reads: vec!["docs/guide.md".to_owned(), "skills/weft/".to_owned()],
    }
}

fn manifest(depends_on: &[(&str, &str)]) -> Manifest {
    Manifest {
        name: "@weft/dashboard".to_owned(),
        depends_on: depends_on
            .iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect::<BTreeMap<_, _>>(),
    }
}

fn refusals(text: &str) -> Vec<String> {
    let manifest = manifest(&[
        ("react", "19.0.0"),
        ("next", "16.0.0"),
        ("@weft/sdk", "workspace:*"),
        ("@scope/thing", "1"),
    ]);
    imports(&dashboard(), &manifest, "web/dashboard/src/pages/a.tsx", text)
}

#[test]
fn reads_every_way_a_module_is_named() {
    let line = r#"import a from "react"; export * from './b'; await import("./c"); require('node:fs'); import "d.css";"#;
    assert_eq!(specifiers(line), ["react", "./b", "./c", "d.css", "node:fs"]);
    assert_eq!(specifiers("import {\n"), Vec::<String>::new());
    assert_eq!(specifiers(r#"} from "@weft/sdk";"#), ["@weft/sdk"]);
}

#[test]
fn takes_no_word_or_sentence_for_an_import() {
    let prose =
        r#"const s = "the settings it carried from Vercel"; importantFrom("x"); load(`${base}/from`);"#;
    assert_eq!(specifiers(prose), Vec::<String>::new());
    assert_eq!(specifiers(r#"x.from("y"); reimport("z")"#), Vec::<String>::new());
    let summary =
        r#"  "jobs.enqueue": { summary: "a path from "/" of production, as import "x" would say" },"#;
    assert_eq!(specifiers(summary), Vec::<String>::new());
    assert_eq!(specifiers(r#"const lazy = () => import("./c"); const r = require("d");"#), ["./c", "d"]);
}

#[test]
fn allows_its_own_files_declared_packages_node_and_what_it_reads() {
    let fine = [
        r#"import { useState } from "react";"#,
        r#"import Link from "next/link";"#,
        r#"import { call } from "@weft/sdk";"#,
        r#"import { x } from "@scope/thing/deep";"#,
        r#"import { readFileSync } from "node:fs";"#,
        r#"import { y } from "../lib/y";"#,
        r#"import guide from "../../../../docs/guide.md?raw";"#,
        r#"import skill from "../../../../skills/weft/SKILL.md?raw";"#,
        r#"// import { z } from "not-declared";"#,
        r#"import { mine } from "@weft/dashboard/lib";"#,
    ];
    for line in fine {
        assert_eq!(refusals(line), Vec::<String>::new(), "{line}");
    }
}

#[test]
fn refuses_a_package_its_manifest_does_not_declare() {
    let found = refusals(r#"import pg from "pg";"#);
    assert_eq!(found.len(), 1);
    assert!(found[0].contains("pg is not in web/dashboard/package.json"), "{found:?}");
    assert!(found[0].starts_with("web/dashboard/src/pages/a.tsx:1:"), "{found:?}");
}

#[test]
fn refuses_a_workspace_package_its_entry_does_not_allow_even_if_declared() {
    let found = refusals(r#"import { Button } from "@weft/ui";"#);
    assert_eq!(found.len(), 1);
    assert!(found[0].contains("may not use @weft/ui"), "{found:?}");
}

#[test]
fn refuses_a_file_outside_its_folder_that_it_does_not_read() {
    let into_another = refusals(r#"import { Button } from "../../../ui/src/button";"#);
    assert!(into_another[0].contains("web/ui/src/button is outside web/dashboard"), "{into_another:?}");
    let beside_what_it_reads = refusals(r#"import x from "../../../../docs/self-hosting.md?raw";"#);
    assert!(beside_what_it_reads[0].contains("docs/self-hosting.md is outside"), "{beside_what_it_reads:?}");
    let above_the_repo = refusals(r#"import x from "../../../../../../etc/passwd";"#);
    assert!(above_the_repo[0].contains("climbs out of the repository"), "{above_the_repo:?}");
}

#[test]
fn refuses_a_workspace_dependency_its_entry_does_not_allow_and_a_name_that_is_not_its_entrys() {
    let others = [dashboard(), Declared { name: "@weft/ui".into(), path: "web/ui".into(), ..dashboard() }];
    let mut wrong = manifest(&[("@weft/sdk", "workspace:*"), ("@weft/ui", "workspace:*"), ("react", "19")]);
    assert_eq!(dependencies(&dashboard(), &wrong, &others).len(), 1, "@weft/ui alone");
    wrong.name = "dashboard".into();
    assert_eq!(dependencies(&dashboard(), &wrong, &others).len(), 2, "and its name");
    let named_without_workspace = manifest(&[("@weft/ui", "1.0.0")]);
    assert_eq!(
        dependencies(&dashboard(), &named_without_workspace, &others).len(),
        1,
        "one of ours, however pinned"
    );
}

#[test]
fn every_listed_package_has_an_entry_and_every_entry_is_listed() {
    let listed = workspace("packages:\n  - dashboard\n  - \"site\"\n");
    assert_eq!(listed, BTreeSet::from(["web/dashboard".to_owned(), "web/site".to_owned()]));
    let found = membership(
        &[dashboard(), Declared { name: "@weftsh/app".into(), path: "web/app-sdk".into(), ..dashboard() }],
        &listed,
    );
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("web/site is in web/pnpm-workspace.yaml"), "{found:?}");
    assert!(found[1].contains("@weftsh/app at web/app-sdk"), "{found:?}");
}

#[test]
fn reads_the_entries_and_a_manifest() {
    let json = serde_json::json!({ "packages": {
        "$comment": "skipped",
        "@weft/dashboard": { "path": "web/dashboard/", "mayUse": ["@weft/sdk"], "reads": ["docs/guide.md", "skills/weft/"] }
    }});
    assert_eq!(parse_declared(&json).unwrap(), [dashboard()]);
    assert!(parse_declared(&serde_json::json!({})).is_err(), "the section is required");
    let package = serde_json::json!({ "name": "@weft/dashboard", "dependencies": { "react": "19.0.0" },
        "devDependencies": { "@weft/sdk": "workspace:*" } });
    assert_eq!(parse_manifest(&package), manifest(&[("react", "19.0.0"), ("@weft/sdk", "workspace:*")]));
}
