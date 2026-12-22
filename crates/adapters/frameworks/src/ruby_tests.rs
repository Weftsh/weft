//! Jekyll's and Middleman's presets (decision 0158): found by their config, with or without a `package.json`, in Vercel's
//! order; built on Ruby's system, the gems a `Gemfile` names installed by Bundler first; and the folder Jekyll's config
//! names.

use weft_adapter_fakes::MemoryFiles;
use weft_domain::{BuildSettings, BuildSystem};
use weft_ports::FrameworkDetector;

use crate::PackageJson;

type Plan = (Option<String>, Option<String>, Option<String>, Option<String>, Option<BuildSystem>);

fn build(files: &[(&str, &str)], named: Option<&str>) -> BuildSettings {
    PackageJson.detect(&MemoryFiles::new(files), named).unwrap().expect("a preset").build
}

/// The framework, install, build and output of a build, and the system it runs on.
fn plan(build: BuildSettings) -> Plan {
    let output = build.output_directory.map(String::from);
    (build.framework, build.install_command, build.build_command, output, build.system)
}

fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

const RUBY: Option<BuildSystem> = Some(BuildSystem::Ruby);
const GEMFILE: (&str, &str) = ("Gemfile", "source \"https://rubygems.org\"\ngem \"jekyll\", \"~> 4.3\"\n");

#[test]
fn builds_a_jekyll_site_on_rubys_system_installing_its_gems_with_bundler() {
    let found = plan(build(&[("_config.yml", "title: Notes\n"), GEMFILE, ("index.md", "# Hi")], None));
    assert_eq!(found, (some("jekyll"), some("bundle install"), some("jekyll build"), some("_site"), RUBY));
}

#[test]
fn builds_a_middleman_site_on_rubys_system() {
    let found =
        plan(build(&[("config.rb", "activate :livereload\n"), ("Gemfile", "gem 'middleman'\n")], None));
    let expected =
        (some("middleman"), some("bundle install"), some("bundle exec middleman build"), some("build"));
    assert_eq!(found, (expected.0, expected.1, expected.2, expected.3, RUBY));
}

#[test]
fn installs_nothing_for_a_jekyll_site_with_no_gemfile_as_vercel_does() {
    let built = build(&[("_config.yml", "title: Notes\n")], None);
    assert_eq!(built.toolchain_ask, None, "no Node is fetched for a site with no package.json");
    assert_eq!(plan(built), (some("jekyll"), None, some("jekyll build"), some("_site"), RUBY));
}

#[test]
fn installs_the_gems_then_the_packages_of_a_jekyll_site_with_a_package_json() {
    let package = r#"{"devDependencies": {"tailwindcss": "4.0.0"}}"#;
    let found = plan(build(&[("package.json", package), ("_config.yml", "title: Notes\n"), GEMFILE], None));
    let install = some("bundle install && npm install");
    assert_eq!(found, (some("jekyll"), install, some("jekyll build"), some("_site"), RUBY));
    let scripted = r#"{"scripts": {"build": "jekyll build --future"}}"#;
    let found = plan(build(&[("package.json", scripted), ("_config.yml", "")], None));
    assert_eq!(found.1, some("npm install"), "no Gemfile, no Bundler");
    assert_eq!(found.2, some("npm run build"));
    assert_eq!(found.4, RUBY);
}

#[test]
fn tries_jekyll_after_hugo_and_middleman_between_brunch_and_zola_as_vercel_does() {
    let hugo = build(&[("config.toml", "baseURL = '/'"), ("_config.yml", "")], None);
    assert_eq!((hugo.framework, hugo.system), (some("hugo"), None));
    let brunch = r#"{"devDependencies": {"brunch": "4.0.0"}}"#;
    assert_eq!(build(&[("package.json", brunch), ("_config.yml", "")], None).framework, some("jekyll"));
    assert_eq!(build(&[("package.json", brunch), ("config.rb", "")], None).framework, some("brunch"));
    let zola = build(&[("config.toml", "base_url = '/'"), ("config.rb", "")], None);
    assert_eq!(zola.framework, some("middleman"));
}

#[test]
fn leaves_a_hexo_site_and_its_config_to_hexo() {
    let package = r#"{"dependencies": {"hexo": "7.0.0"}}"#;
    let found = build(&[("package.json", package), ("_config.yml", "title: Hexo\n")], None);
    assert_eq!((found.framework, found.system), (some("hexo"), None));
}

#[test]
fn serves_the_folder_jekylls_config_names_as_its_destination() {
    let cases = [
        ("destination: public\n", "public"),
        ("title: x\ndestination: \"./out/site/\"\n", "out/site"),
        ("destination: 'docs' # for Pages\n", "docs"),
        ("Destination: public\n", "_site"),
        ("destination: ../elsewhere\n", "_site"),
        ("destination: /var/www\n", "_site"),
        ("defaults:\n  destination: nested\n", "_site"),
        ("", "_site"),
    ];
    for (config, folder) in cases {
        let found = build(&[("_config.yml", config)], None);
        assert_eq!(found.output_directory, Some(folder.into()), "{config:?}");
    }
}

#[test]
fn builds_on_rubys_system_the_preset_vercel_json_names() {
    let named = build(&[("site.yml", "")], Some("jekyll"));
    assert_eq!(plan(named), (some("jekyll"), None, some("jekyll build"), some("_site"), RUBY));
    let package = r#"{"scripts": {"build": "middleman build"}}"#;
    let middleman = build(&[("package.json", package), ("Gemfile", "")], Some("middleman"));
    assert_eq!(middleman.system, RUBY);
    assert_eq!(middleman.install_command, some("bundle install && npm install"));
}
