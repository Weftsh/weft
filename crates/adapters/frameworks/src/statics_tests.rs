//! Vercel's presets for sites a build turns into files, and the order detection tries them in.

use weft_adapter_fakes::MemoryFiles;
use weft_domain::{OutputWithin, Preset};

use crate::PackageJson;
use weft_ports::FrameworkDetector;

fn detect(files: &[(&str, &str)]) -> Preset {
    PackageJson.detect(&MemoryFiles::new(files), None).unwrap().expect("package.json is there")
}

fn uses(dependencies: &[&str]) -> String {
    let named: Vec<String> = dependencies.iter().map(|name| format!("\"{name}\":\"1.0.0\"")).collect();
    format!("{{\"devDependencies\":{{{}}}}}", named.join(","))
}

/// The framework, build command and output directory a repository holding only these dependencies gets.
fn preset(dependencies: &[&str]) -> (String, String, String) {
    let found = detect(&[("package.json", &uses(dependencies))]);
    let build = found.build;
    (
        build.framework.unwrap_or_default(),
        build.build_command.unwrap_or_default(),
        build.output_directory.map(String::from).unwrap_or_default(),
    )
}

fn owned(framework: &str, build: &str, output: &str) -> (String, String, String) {
    (framework.to_owned(), build.to_owned(), output.to_owned())
}

#[test]
fn builds_and_serves_each_static_site_as_vercels_preset_does() {
    let cases = [
        (&["hexo"][..], owned("hexo", "hexo generate", "public")),
        (&["@11ty/eleventy"], owned("eleventy", "npx @11ty/eleventy", "_site")),
        (&["@docusaurus/core"], owned("docusaurus-2", "docusaurus build", "build")),
        (&["preact-cli"], owned("preact", "preact build", "build")),
        (&["ember-cli"], owned("ember", "ember build", "dist")),
        (&["@vue/cli-service"], owned("vue", "vue-cli-service build", "dist")),
        (&["@angular/cli"], owned("angular", "ng build", "dist")),
        (&["svelte", "sirv-cli"], owned("svelte", "rollup -c", "public")),
        (&["react-dev-utils"], owned("create-react-app", "react-scripts build", "build")),
        (&["gridsome"], owned("gridsome", "gridsome build", "dist")),
        (&["sapper"], owned("sapper", "sapper export", "__sapper__/export")),
        (&["@stencil/core"], owned("stencil", "stencil build", "www")),
        (&["vitepress"], owned("vitepress", "vitepress build docs", "docs/.vitepress/dist")),
        (&["vuepress"], owned("vuepress", "vuepress build src", "src/.vuepress/dist")),
        (&["parcel"], owned("parcel", "parcel build", "dist")),
        (&["storybook"], owned("storybook", "storybook build", "storybook-static")),
    ];
    for (dependencies, wanted) in cases {
        assert_eq!(preset(dependencies), wanted, "{dependencies:?}");
    }
}

#[test]
fn tries_them_in_vercels_order() {
    // Scully is built on Angular, Ionic Angular too: each comes first.
    assert_eq!(preset(&["@angular/cli", "@scullyio/init"]).0, "scully");
    assert_eq!(preset(&["@angular/cli", "@ionic/angular"]).0, "ionic-angular");
    // Ionic React builds as Create React App does, unless Vite builds it, which supersedes it.
    assert_eq!(preset(&["@ionic/react", "react-scripts"]).0, "ionic-react");
    assert_eq!(preset(&["@ionic/react", "vite"]).0, "vite");
    // Vite comes before VitePress, and Nitro supersedes Vite.
    assert_eq!(preset(&["vite", "vitepress"]).0, "vite");
    assert_eq!(preset(&["nitro", "vite"]).0, "nitro");
    // An app that keeps Storybook beside what it deploys deploys that.
    assert_eq!(preset(&["next", "storybook"]).0, "nextjs");
    assert_eq!(preset(&["vite", "storybook"]).0, "vite");
}

#[test]
fn reads_what_a_preset_finds_in_the_checkout() {
    let bare = r#"{"name":"site"}"#;
    let framework = |files: &[(&str, &str)]| detect(files).build.framework.unwrap_or_default();
    assert_eq!(framework(&[("package.json", bare), (".dojorc", "{}")]), "dojo");
    assert_eq!(framework(&[("package.json", bare), ("brunch-config.js", "")]), "brunch");
    let sanity = uses(&["sanity"]);
    assert_eq!(framework(&[("package.json", &sanity), ("sanity.config.ts", "")]), "sanity");
    assert_eq!(framework(&[("package.json", &sanity)]), "other");
    let old = r#"{"dependencies":{"@sanity/cli":"^2.36.2"}}"#;
    assert_eq!(framework(&[("package.json", old), ("sanity.json", "{}")]), "sanity-v2");
    let new = r#"{"dependencies":{"@sanity/cli":"^3.1.0"}}"#;
    assert_eq!(framework(&[("package.json", new), ("sanity.json", "{}")]), "other");
}

#[test]
fn builds_storybook_with_its_own_command_whatever_the_build_script_says() {
    let scripted = r#"{"scripts":{"build":"next build"},"devDependencies":{"storybook":"8"}}"#;
    let preset = PackageJson.detect(&MemoryFiles::new(&[("package.json", scripted)]), Some("storybook"));
    let build = preset.unwrap().unwrap().build;
    assert_eq!(build.build_command.as_deref(), Some("storybook build"));
    assert_eq!(build.output_directory, Some("storybook-static".into()));
    // Any other preset runs the build script.
    let docs = r#"{"scripts":{"build":"docusaurus build --out-dir build"},"devDependencies":{"@docusaurus/core":"3"}}"#;
    assert_eq!(detect(&[("package.json", docs)]).build.build_command.as_deref(), Some("npm run build"));
}

#[test]
fn leaves_where_in_its_output_a_site_is_to_its_build_where_only_the_build_can_say() {
    let within = |dependencies: &[&str]| detect(&[("package.json", &uses(dependencies))]).build.output_within;
    assert_eq!(within(&["@docusaurus/core"]), Some(OutputWithin::OnlyFolder));
    assert_eq!(within(&["@angular/cli"]), Some(OutputWithin::OnlyFolderOrBrowser));
    assert_eq!(within(&["polymer-cli"]), Some(OutputWithin::FirstUndotted));
    assert_eq!(within(&["@vue/cli-service"]), None);
}
