//! Each web gate's list of inputs, held to the files that say what the gate starts and reads. A list written by hand
//! beside those files fell behind them: the Stripe and DNS stand-ins were on none, so a pull request that broke one was
//! green (#726).

use std::path::Path;

use super::*;

/// `path`, as a file in the folder `dir` writes it (`../../tools/x.mjs`), from the repository's root; `None` when it
/// leaves the repository.
fn from_root(dir: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').collect();
    for part in path.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

fn folder(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// What stands in `text` after each `before`, up to the first character no path here holds.
fn paths_after<'a>(text: &'a str, before: &str) -> Vec<&'a str> {
    let ends = |c: char| c.is_whitespace() || "\"'`?$".contains(c);
    text.split(before).skip(1).filter_map(|rest| rest.split(ends).next()).collect()
}

/// The scripts a Playwright config in `dir` starts from `tools/`, and what each imports from its own folder, by way of
/// one another too.
fn stand_ins(dir: &str, config: &str, read: impl Fn(&str) -> String) -> BTreeSet<String> {
    let started = paths_after(config, "node ").into_iter().filter_map(|path| from_root(dir, path));
    with_imports(started.filter(|file| file.starts_with("tools/")).collect(), read)
}

/// The files of `unread` and what each imports from its own folder, by way of one another too.
fn with_imports(mut unread: Vec<String>, read: impl Fn(&str) -> String) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    while let Some(file) = unread.pop() {
        if !found.insert(file.clone()) {
            continue;
        }
        let text = read(&file);
        for import in ["from \"./", "import \"./", "import(\"./"] {
            unread
                .extend(paths_after(&text, import).iter().filter_map(|path| from_root(folder(&file), path)));
        }
    }
    found
}

#[test]
fn every_stand_in_the_dashboards_tests_start_runs_the_dashboards_gate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let read =
        |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    let started = stand_ins("web/dashboard", &read("web/dashboard/playwright.config.ts"), read);
    assert!(
        !started.is_empty(),
        "no `node ../../tools/...` found in web/dashboard/playwright.config.ts: if it starts its stand-ins another \
         way now, teach `stand_ins` to read that"
    );
    let forgotten: Vec<&String> =
        started.iter().filter(|file| !plan_for(&files(&[file.as_str()]), &workspace()).dashboard).collect();
    assert!(
        forgotten.is_empty(),
        "the dashboard's tests run against {forgotten:?}, and a change to one alone does not run them: add it to \
         `DASHBOARD_INPUTS` in xtask/src/affected_web.rs"
    );
}

/// Playwright is there once the web lint has installed it, so that is where they run.
#[test]
fn every_file_the_walks_browser_tests_import_runs_them() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let tests: Vec<String> = crate::web_tests::Suite::Walk
        .patterns(&root)
        .unwrap()
        .into_iter()
        .map(|pattern| pattern.text)
        .collect();
    let read = with_imports(tests, |file| std::fs::read_to_string(root.join(file)).unwrap());
    assert!(read.contains("tools/walk/browser.mjs") && read.contains("tools/walk/stack.mjs"), "{read:?}");
    for file in read {
        assert!(
            plan_for(&files(&[file.as_str()]), &workspace()).web_lint,
            "{file}: add it to `WEB_LINT_INPUTS`"
        );
    }
    assert!(!plan_for(&files(&["tools/walk/areas/website.mjs"]), &workspace()).web_lint);
}

#[test]
fn a_stand_in_is_found_by_the_config_that_starts_it_and_by_every_import_on_the_way() {
    let config =
        "webServer: [{ command: `node ../../tools/e2e/pay.mjs ${PAY} ${URL}/hook` }, { command: BIN }]";
    let read = |file: &str| match file {
        "tools/e2e/pay.mjs" => {
            "import http from \"node:http\";\nimport {\n  a,\n} from \"./pay-a.mjs\";".to_owned()
        }
        "tools/e2e/pay-a.mjs" => "import \"./pay-b.mjs\";\nimport { pay } from \"./pay.mjs\";".to_owned(),
        "tools/e2e/pay-b.mjs" => String::new(),
        other => panic!("{other} is nothing the config reaches"),
    };
    let found = stand_ins("web/dashboard", config, read);
    assert_eq!(
        found.into_iter().collect::<Vec<_>>(),
        ["tools/e2e/pay-a.mjs", "tools/e2e/pay-b.mjs", "tools/e2e/pay.mjs"]
    );
    assert!(stand_ins("web/dashboard", "command: start(PAY)", |_| String::new()).is_empty());
}

/// The files outside `web/` that the site's pages, scripts and tests name by a relative path.
fn read_by_the_site(root: &Path) -> BTreeSet<String> {
    let tracked: BTreeSet<String> = crate::scan::repo_files(root).expect("ls-files").into_iter().collect();
    let code = |file: &&String| {
        file.starts_with("web/site/") && [".ts", ".mjs", ".astro"].iter().any(|end| file.ends_with(end))
    };
    let mut read = BTreeSet::new();
    for file in tracked.iter().filter(code) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        let named = paths_after(&text, "\"../").into_iter().filter_map(|rest| {
            from_root(folder(file), &format!("../{rest}")).filter(|path| !path.starts_with("web/"))
        });
        read.extend(named.filter(|path| tracked.contains(path)));
    }
    read
}

#[test]
fn every_file_outside_web_that_the_site_reads_runs_the_sites_gate() {
    let read = read_by_the_site(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."));
    for known in [
        "docs/openapi.json",
        "bins/cli/src/site_tools.txt",
        "crates/domain/src/cron_answers.json",
        ".github/deploy/Caddyfile",
    ] {
        assert!(read.contains(known), "{known} is read by the site, and not found in {read:?}");
    }
    let forgotten: Vec<&String> =
        read.iter().filter(|file| plan_for(&files(&[file.as_str()]), &workspace()).site.is_none()).collect();
    assert!(
        forgotten.is_empty(),
        "web/site reads {forgotten:?}, and a change to one alone does not run its gate: add it to `SITE_INPUTS` in \
         xtask/src/affected_web.rs"
    );
}

/// The control plane's code that answers the site's pages, which the site's gate starts it for: the files beside the one
/// that names the paths they fetch (`"/api/tools/vps-size"`), and the adapters those hand their answer on from.
fn answers_the_site(root: &Path) -> BTreeSet<String> {
    let read =
        |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    let config = read("web/site/playwright.config.ts");
    assert_eq!(
        paths_after(&config, "target/debug/"),
        ["weft-control-plane"],
        "web/site/playwright.config.ts starts other programs now: teach `answers_the_site` where their code is"
    );
    let tracked = crate::scan::repo_files(root).expect("ls-files");
    let code: Vec<(&str, String)> = tracked
        .iter()
        .filter(|file| file.starts_with("bins/control-plane/src/") && file.ends_with(".rs"))
        .filter(|file| !file.ends_with("tests.rs"))
        .map(|file| (file.as_str(), read(file)))
        .collect();
    let mut answers = BTreeSet::new();
    for script in tracked.iter().filter(|file| file.starts_with("web/site/src/")) {
        let Ok(text) = std::fs::read_to_string(root.join(script)) else { continue };
        for path in paths_after(&text, "fetch(\"/api/") {
            let named = format!("\"/api/{path}\"");
            let (route, _) = code.iter().find(|(_, text)| text.contains(&named)).unwrap_or_else(|| {
                panic!("{script} fetches {named}, which no file of the control plane names")
            });
            for (file, text) in code.iter().filter(|(file, _)| folder(file) == folder(route)) {
                answers.insert((*file).to_owned());
                let adapters = text.lines().filter_map(|line| line.strip_prefix("use weft_adapter_"));
                // PostHog's counts a call and answers nothing.
                for name in
                    adapters.filter_map(|line| line.split("::").next()).filter(|name| *name != "posthog")
                {
                    let lib = format!("crates/adapters/{}/src/lib.rs", name.replace('_', "-"));
                    assert!(tracked.contains(&lib), "{file} uses weft_adapter_{name}, and there is no {lib}");
                    answers.insert(lib);
                }
            }
        }
    }
    answers
}

#[test]
fn what_answers_the_sites_pages_runs_the_sites_gate_and_moves_no_page() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let answers = answers_the_site(&root);
    for known in [
        "bins/control-plane/src/http/tools/vps_size.rs",
        "bins/control-plane/src/http/tools/domain_check.rs",
        "crates/adapters/config-vercel/src/lib.rs",
    ] {
        assert!(answers.contains(known), "{known} answers the site, and is not found in {answers:?}");
    }
    let site = |file: &str| plan_for(&files(&[file]), &workspace()).site;
    let forgotten: Vec<&String> = answers.iter().filter(|file| site(file).is_none()).collect();
    assert!(
        forgotten.is_empty(),
        "the site's pages get their answers from {forgotten:?}, and a change to one alone does not run its gate: add \
         it to `SITE_INPUTS` in xtask/src/affected_web.rs"
    );
    // Lighthouse serves the built pages with no control plane, and measures none that asks one.
    let measured =
        std::fs::read_to_string(root.join("web/site/tests/lighthouse.mjs")).expect("lighthouse.mjs");
    assert!(!measured.contains("\"/tools"), "Lighthouse measures a tool's page now: say so in `ONE_PAGE`");
    for file in &answers {
        assert_eq!(
            site(file),
            Some(Pages::Only(BTreeSet::new())),
            "{file} is on no page Lighthouse measures"
        );
    }
}

#[test]
fn what_only_the_sites_tests_read_moves_no_page_and_still_runs_its_rust_tests() {
    let mut packages = workspace();
    packages.push(package("weft-contracts", "crates/contracts", &[("weft-domain", DepKind::Normal)]));
    packages.push(package("weft-cli", "bins/cli", &[("weft-contracts", DepKind::Normal)]));
    for (file, rust) in [
        ("docs/openapi.json", crates(&["weft-contracts", "weft-cli"])),
        ("bins/cli/src/site_tools.txt", crates(&["weft-cli"])),
    ] {
        let plan = plan_for(&files(&[file]), &packages);
        assert_eq!(plan.site, Some(Pages::Only(BTreeSet::new())), "{file} is on no page Lighthouse measures");
        assert_eq!(plan.rust, rust, "{file}");
    }
}

#[test]
fn either_cron_parser_or_the_answers_they_share_runs_both_their_tests() {
    for file in [
        "crates/domain/src/cron.rs",
        "crates/domain/src/cron_answers.json",
        "crates/domain/src/cron_answers_tests.rs",
        "web/site/src/tools/cron-healthcheck/cron.ts",
    ] {
        let plan = plan_for(&files(&[file]), &workspace());
        assert!(plan.site.is_some(), "{file} runs the site's tests");
        assert!(plan.rust.has("weft-domain"), "{file} runs the domain's: {:?}", plan.rust);
    }
}

#[test]
fn the_roots_pin_of_pnpm_runs_every_web_gate_and_no_crates_tests() {
    let plan = plan_for(&files(&["package.json"]), &workspace());
    assert_eq!(plan.site, Some(Pages::Every));
    assert!(plan.dashboard && plan.app_sdk && plan.web_lint);
    assert_eq!(plan.rust, crates(&[]));
}
