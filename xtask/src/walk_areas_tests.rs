use super::*;
use crate::scan::in_every_layout;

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

/// The lines of #1841, as they stood in the two files.
const DASHBOARD: &str = r#"  ({ own, machine: e, host: gallery, visitor } = await furnish({ login: "da-own", member: "da-mem", project: "gallery", network: "hall", name: "e", at: "127.0.0.5" }));"#;
const STORAGE: &str = r#"  e = await server(zoe, { name: "e", address: "127.0.0.47" });"#;

#[test]
fn refuses_two_areas_that_name_a_server_the_same() {
    let area = |line: &str| format!("// Core: most apps are one\n// Covers: web\n{line}\n");
    let (dashboard, storage) = (area(DASHBOARD), area(STORAGE));
    let problems = found(&[("dashboard", &dashboard), ("storage", &storage)], &["web/a.ts"]);
    let [problem] = problems.as_slice() else { panic!("{problems:?}") };
    let said = "tools/walk/areas/dashboard.mjs and tools/walk/areas/storage.mjs both call a server `e`";
    assert!(problem.starts_with(said), "{problem}");
    // One area may start a server of its own again, as the guard in `tools/walk/team.mjs` has it.
    assert_eq!(found(&[("storage", &format!("{storage}{STORAGE}\n"))], &["web/a.ts"]), [""; 0]);
}

#[test]
fn refuses_two_areas_that_make_a_project_of_one_name() {
    let area = |lines: &str| format!("// Core: most apps are one\n// Covers: web\n{lines}\n");
    let (freeze, networks) = (area(projects::tests::FREEZE), area(projects::tests::NETWORKS));
    let problems = found(&[("freeze", &freeze), ("networks", &networks)], &["web/a.ts"]);
    let [problem] = problems.as_slice() else { panic!("{problems:?}") };
    let said = "tools/walk/areas/freeze.mjs and tools/walk/areas/networks.mjs both make a project `tardy`";
    assert!(problem.starts_with(said), "{problem}");
    // One area may ask for a name again, to see it refused.
    let again = format!("{networks}{}\n", projects::tests::NETWORKS);
    assert_eq!(found(&[("networks", &again)], &["web/a.ts"]), [""; 0]);
}

#[test]
fn a_server_is_what_has_a_name_and_an_address() {
    let servers = |text| Area::read("shop", text).servers.into_iter().collect::<Vec<_>>();
    assert_eq!(servers(DASHBOARD), ["e"]);
    assert_eq!(
        servers(r#"new Server({ id, key: await handed(cloud, machine), name: "r", address: "127.0.0.18" })"#),
        ["r"]
    );
    assert_eq!(
        servers(r#"[{ name: "w", address: "127.0.0.23" }, { name: "x", address: "127.0.0.24" }]"#),
        ["w", "x"]
    );
    assert_eq!(
        servers("{\n  address: HERE,\n  name: \"n\",\n  internet: { dns: \"127.0.0.14\" },\n}"),
        ["n"]
    );
    // An object between the two, as the review of #1848 has it.
    assert_eq!(servers(r#"server(zoe, { name: "e", env: { X: "1" }, address: "127.0.0.48" })"#), ["e"]);
    assert_eq!(servers(r#"{ name: "w", internet: { dns: "127.0.0.14" }, address: "127.0.0.23" }"#), ["w"]);
    // Each of the three quotes a script takes, the single ones as the review of #1890 has them.
    assert_eq!(servers(r#"server(zoe, { name: 'edge', address: "127.0.0.47" })"#), ["edge"]);
    assert_eq!(servers(r#"server(zoe, { name: `edge`, address: "127.0.0.47" })"#), ["edge"]);
    // Known only once it runs, a project's own name, what takes one, and an address that is another's.
    for none in [
        "new Server({ id, key, name: `bl${n}`, address: `127.0.0.${27 + n}` })",
        "{ name: `${kind}`, address: \"127.0.0.27\" }",
        r#"{ name: "gate", scripts: { start: "node server.js" } }"#,
        "function furnish({ login, name, at })",
        r#"{ name: "gate", internet: { address: "127.0.0.14" } }"#,
    ] {
        assert_eq!(servers(none), [""; 0], "{none}");
    }
}

#[test]
fn sees_a_server_in_every_layout() {
    let as_it_runs = "a name made as the walk runs is held by the guard in tools/walk/team.mjs";
    let passed_over = [("put together", as_it_runs), ("by a name", as_it_runs)];
    let server = "server(zoe, { name: \"edge\", address: \"127.0.0.47\" })";
    in_every_layout(server, "\"edge\"", &passed_over, |text| {
        Area::read("shop", text).servers.contains("edge")
    });
}

#[test]
fn refuses_a_status_line_looked_for_on_the_whole_page() {
    let asked = |code: &str| {
        let text = format!("// Core: most apps are one\n// Covers: web\n{code}\n");
        found(&[("servers", &text)], &["web/a.ts"])
    };
    // As heavy run 52771290048 met it, and its other spellings.
    for whole in [
        r#"const note = page.getByRole("status").filter({ hasText: b.id });"#,
        "await page.getByRole('status').innerText();",
        "await page.getByRole(`status`, { name: \"Saved\" }).innerText();",
        "const theirs = await person();\nawait theirs.getByRole(\"status\").waitFor();",
        "let back = await person({ width: 375 });\nawait back\n  .getByRole(\"status\").waitFor();",
    ] {
        let problems = asked(whole);
        let [problem] = problems.as_slice() else { panic!("{whole}: {problems:?}") };
        assert!(problem.starts_with("tools/walk/areas/servers.mjs"), "{problem}");
        assert!(problem.contains("`statusLines(page)` of tools/walk/browser.mjs"), "{problem}");
    }
    for well in [
        r#"await line.getByRole("status").innerText();"#,
        r#"await form.getByRole("status").innerText();"#,
        r#"await homepage.getByRole("status").innerText();"#,
        r#"await page.getByRole("dialog").getByRole("status").innerText();"#,
        r#"await page.getByRole("button", { name: "status" }).click();"#,
        r#"await statusLines(page).filter({ hasText: b.id }).waitFor();"#,
        r#"// page.getByRole("status") finds the announcer too"#,
    ] {
        assert_eq!(asked(well), [""; 0], "{well}");
    }
}

#[test]
fn sees_a_status_line_of_a_page_in_every_layout() {
    let not_so_far = "no area gives a role by a name, and a step that does is read by its reviewer";
    let passed_over = [
        ("by a name", not_so_far),
        ("put together", not_so_far),
        ("type arguments", "an area is JavaScript, which has none"),
    ];
    in_every_layout("page.getByRole(\"status\")", "\"status\"", &passed_over, |text| {
        Area::read("servers", text).asks_the_whole_page
    });
}
