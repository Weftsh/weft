//! What each preset routes, as Vercel's `defaultRoutes` (decision 0146).

use weft_adapter_fakes::MemoryFiles;
use weft_domain::{ConfigKind, DefaultRoutes, DeploySpec, RouteTable};
use weft_ports::FrameworkDetector;

use crate::PackageJson;
use crate::statics::{AFTER_VITE, BEFORE_CRA, BEFORE_VITE};

fn routes_of(files: &[(&str, &str)], named: Option<&str>) -> Option<DefaultRoutes> {
    let preset = PackageJson.detect(&MemoryFiles::new(files), named).unwrap().expect("package.json is there");
    preset.build.default_routes
}

fn with(dependencies: &[&str]) -> String {
    let named: Vec<String> = dependencies.iter().map(|name| format!("\"{name}\":\"1.0.0\"")).collect();
    format!("{{\"devDependencies\":{{{}}}}}", named.join(","))
}

fn fallback(dependencies: &[&str]) -> Option<String> {
    let routes = routes_of(&[("package.json", &with(dependencies))], None)?;
    routes.fallback.map(|f| f.page)
}

#[test]
fn sends_every_path_of_a_single_page_app_to_its_index_as_vercel_does() {
    for app in [
        &["@angular/cli"][..],
        &["preact-cli"],
        &["ember-cli"],
        &["polymer-cli"],
        &["@ionic/angular"],
        &["umi"],
        &["svelte", "sirv-cli"],
        &["@dojo/framework"],
        &["@vue/cli-service"],
        &["@stencil/core"],
        &["react-scripts"],
        &["@ionic/react"],
    ] {
        assert_eq!(fallback(app).as_deref(), Some("/index.html"), "{app:?}");
    }
    let sanity = [("package.json", with(&["sanity"])), ("sanity.config.ts", String::new())];
    let files: Vec<(&str, &str)> = sanity.iter().map(|(k, v)| (*k, v.as_str())).collect();
    assert!(routes_of(&files, None).and_then(|r| r.fallback).is_some());
}

#[test]
fn falls_back_nowhere_for_a_site_whose_every_page_is_a_file() {
    for site in [
        &["vite"][..],
        &["@11ty/eleventy"],
        &["hexo"],
        &["@docusaurus/core"],
        &["gatsby"],
        &["vitepress"],
        &["storybook"],
        &["parcel"],
        &["saber"],
    ] {
        assert_eq!(fallback(site), None, "{site:?}");
    }
}

#[test]
fn leaves_create_react_apps_missing_static_files_not_found_and_keeps_its_index_uncached() {
    let routes = routes_of(&[("package.json", &with(&["react-scripts"]))], None).expect("routes");
    assert_eq!(routes.not_found, ["/static/(.*)"]);
    let page = routes.fallback.expect("a fallback");
    assert_eq!(page.headers, [("cache-control".to_owned(), "s-maxage=0".to_owned())]);
    let sources: Vec<&str> = routes.headers.iter().map(|h| h.src.as_str()).collect();
    assert_eq!(sources, ["/static/(.*)", "/service-worker.js"]);
}

#[test]
fn routes_astros_files_only_where_astro_builds_files() {
    let files = routes_of(&[("package.json", &with(&["astro"]))], None).expect("routes");
    let sources: Vec<&str> = files.headers.iter().map(|h| h.src.as_str()).collect();
    assert_eq!(sources, ["^/assets/(.*)$", "^/_astro/(.*)$"]);
    assert_eq!(routes_of(&[("package.json", &with(&["astro", "@astrojs/node"]))], None), None, "a server");
}

#[test]
fn routes_as_the_preset_vercel_json_names() {
    let routes = routes_of(&[("package.json", "{}")], Some("create-react-app")).expect("routes");
    assert_eq!(routes.not_found, ["/static/(.*)"]);
    assert_eq!(routes_of(&[("package.json", "{}")], Some("other")), None);
}

#[test]
fn compiles_every_presets_routes() {
    for site in BEFORE_CRA.iter().chain(BEFORE_VITE).chain(AFTER_VITE) {
        let mut spec = DeploySpec::empty(ConfigKind::Detected);
        spec.build.default_routes = site.routes.map(crate::routes::Routes::to_domain);
        assert!(RouteTable::compile(&spec).is_ok(), "{}", site.id);
    }
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.build.default_routes = Some(crate::routes::ASTRO.to_domain());
    assert!(RouteTable::compile(&spec).is_ok());
}
