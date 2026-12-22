//! Hugo's and Zola's presets (decision 0157): found by their config, with or without a `package.json`, their program
//! asked for, and the folder Hugo's config names.

use weft_adapter_fakes::MemoryFiles;
use weft_domain::{Preset, ProgramAsk, SiteProgram};
use weft_ports::FrameworkDetector;

use crate::PackageJson;

fn detect(files: &[(&str, &str)], named: Option<&str>) -> Option<Preset> {
    PackageJson.detect(&MemoryFiles::new(files), named).unwrap()
}

/// The framework, install, build and output a repository of these files gets, and the program its build asks for.
fn plan(files: &[(&str, &str)]) -> (String, Option<String>, String, String, Option<ProgramAsk>) {
    let build = detect(files, None).expect("a preset").build;
    (
        build.framework.unwrap_or_default(),
        build.install_command,
        build.build_command.unwrap_or_default(),
        build.output_directory.map(String::from).unwrap_or_default(),
        build.toolchain_ask.and_then(|ask| ask.program),
    )
}

const HUGO: Option<ProgramAsk> = Some(ProgramAsk::of(SiteProgram::Hugo));
const ZOLA: Option<ProgramAsk> = Some(ProgramAsk::of(SiteProgram::Zola));

fn owned(framework: &str, build: &str, output: &str) -> (String, Option<String>, String, String) {
    (framework.to_owned(), None, build.to_owned(), output.to_owned())
}

fn without_program(
    plan: (String, Option<String>, String, String, Option<ProgramAsk>),
) -> (String, Option<String>, String, String) {
    (plan.0, plan.1, plan.2, plan.3)
}

#[test]
fn builds_a_hugo_site_with_no_package_json_by_each_name_its_config_takes() {
    for config in ["config.toml", "config.yaml", "config.json", "hugo.toml", "hugo.yaml", "hugo.json"] {
        let found = plan(&[(config, "baseURL = 'https://example.org/'"), ("content/_index.md", "# Hi")]);
        assert_eq!(found.4, HUGO, "{config}");
        assert_eq!(without_program(found), owned("hugo", "hugo --gc", "public"), "{config}");
    }
}

#[test]
fn builds_a_zola_site_with_no_package_json() {
    let found = plan(&[("config.toml", "base_url = \"https://example.org\"\ntitle = \"Zola\"")]);
    assert_eq!(found.4, ZOLA);
    assert_eq!(without_program(found), owned("zola", "zola build", "public"));
}

#[test]
fn leaves_a_repository_that_is_neither_to_be_served_as_it_is() {
    assert_eq!(detect(&[("config.toml", "title = 'no address'"), ("index.html", "<p>hi</p>")], None), None);
    assert_eq!(detect(&[("config.yaml", "base_url: https://example.org")], None), None);
    assert_eq!(detect(&[("index.html", "<p>hi</p>")], Some("nextjs")), None);
}

#[test]
fn builds_the_program_vercel_json_names_even_with_no_config_it_knows() {
    let preset = detect(&[("site.toml", "baseURL = '/'")], Some("hugo")).expect("a preset");
    assert_eq!(preset.build.framework.as_deref(), Some("hugo"));
    assert_eq!(preset.build.toolchain_ask.and_then(|ask| ask.program), HUGO);
    let zola = detect(&[], Some("zola")).expect("a preset");
    assert_eq!(zola.build.build_command.as_deref(), Some("zola build"));
}

#[test]
fn installs_and_runs_the_build_script_of_a_hugo_site_with_a_package_json() {
    let package = r#"{"devDependencies": {"tailwindcss": "4.0.0"}}"#;
    let found = plan(&[("package.json", package), ("hugo.toml", "baseURL = '/'")]);
    assert_eq!(found.4, HUGO);
    assert_eq!(
        without_program(found),
        ("hugo".to_owned(), Some("npm install".to_owned()), "hugo --gc".to_owned(), "public".to_owned())
    );
    let scripted = r#"{"scripts": {"build": "hugo --minify"}}"#;
    let found = plan(&[("package.json", scripted), ("hugo.toml", "baseURL = '/'")]);
    assert_eq!((found.2.as_str(), found.4), ("npm run build", HUGO));
}

#[test]
fn tries_hugo_before_brunch_and_zola_after_it_as_vercel_does() {
    let brunch = r#"{"devDependencies": {"brunch": "4.0.0"}}"#;
    let hugo = plan(&[("package.json", brunch), ("config.toml", "baseURL = '/'")]);
    assert_eq!((hugo.0.as_str(), hugo.4), ("hugo", HUGO));
    let zola = plan(&[("package.json", brunch), ("config.toml", "base_url = '/'")]);
    assert_eq!((zola.0.as_str(), zola.4), ("brunch", None));
    // Hugo comes first where a config holds both.
    let both = plan(&[("config.toml", "baseURL = '/'\nbase_url = '/'")]);
    assert_eq!(both.4, HUGO);
}

#[test]
fn serves_the_folder_hugos_config_publishes_into() {
    let cases = [
        ("hugo.toml", "baseURL = '/'\npublishDir = \"dist\"", "dist"),
        ("hugo.toml", "baseURL = '/'\npublishdir = 'site/out/' # where\n", "site/out"),
        ("config.yaml", "baseURL: /\npublishDir: ./build # where\n", "build"),
        ("config.yaml", "baseURL: /\nparams:\n  publishDir: nested\n", "public"),
        ("config.json", r#"{"baseURL": "/", "PublishDir": "www"}"#, "www"),
        ("hugo.toml", "baseURL = '/'\n[params]\npublishDir = 'nested'", "public"),
        ("hugo.toml", "baseURL = '/'\npublishDir = '../outside'", "public"),
        ("hugo.toml", "baseURL = '/'\npublishDir = '/srv/www'", "public"),
        ("hugo.toml", "baseURL = '/'\npublishDir = ''", "public"),
    ];
    for (config, text, folder) in cases {
        assert_eq!(plan(&[(config, text)]).3, folder, "{text}");
    }
    // Hugo reads only the first config it finds, `hugo.*` before `config.*`.
    let both = [("hugo.toml", "baseURL = '/'"), ("config.toml", "baseURL = '/'\npublishDir = 'old'")];
    assert_eq!(plan(&both).3, "public");
}
