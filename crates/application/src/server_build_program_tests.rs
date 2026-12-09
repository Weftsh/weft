//! A Hugo or Zola site's program (decision 0157): asked for by its preset or by the variable that names its version,
//! at that version or Vercel's default, provided first on every command's `PATH`, and exactly it again on a rebuild.

use std::collections::BTreeMap;

use weft_adapter_fakes::MemoryToolchains;
use weft_domain::{ProgramVersion, SiteProgram, Version};
use weft_testkit::toolchains::Published;

use super::{ROOT, build_with, folder};

fn toolchains() -> MemoryToolchains {
    let published = Published::usual();
    let digest = Some("GitHub's digest".to_owned());
    let mut toolchains = MemoryToolchains::new(ROOT.into(), published.node, published.managers);
    for program in published.programs {
        toolchains = toolchains.with_program(program.release, digest.clone(), false);
    }
    toolchains
}

fn vars(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

const ZOLA_SITE: &[(&str, &str)] =
    &[("config.toml", "base_url = 'https://example.org'"), ("content/_index.md", "")];

#[test]
fn builds_a_zola_site_on_vercels_default_zola_first_on_its_path() {
    let (outcome, handed, said) = build_with(ZOLA_SITE, &toolchains(), None, &BTreeMap::new());
    assert_eq!(outcome.result, Ok(()));
    let spec = outcome.spec.unwrap();
    assert_eq!(spec.build.toolchain.unwrap().to_string(), "Node 22.11.0 with npm and Zola 0.13.0");
    assert_eq!(said, ["Node 22.11.0, fetched from nodejs.org", "Zola 0.13.0, fetched from github.com"]);
    assert_eq!(handed, [vec![folder("zola", "0.13.0"), folder("node", "22.11.0")]], "only the build runs");
    assert_eq!(spec.build.output_directory.as_deref(), Some("public"));
}

#[test]
fn builds_on_the_release_the_projects_variable_names() {
    let env = vars(&[("ZOLA_VERSION", "0.19.1")]);
    let (outcome, handed, _) = build_with(ZOLA_SITE, &toolchains(), None, &env);
    let ran = outcome.spec.unwrap().build.toolchain.unwrap();
    assert_eq!(
        ran.program,
        Some(ProgramVersion { program: SiteProgram::Zola, version: Version::new(0, 19, 1) })
    );
    assert_eq!(handed[0][0], folder("zola", "0.19.1"));
}

#[test]
fn fails_a_build_whose_variable_names_no_version() {
    let env = vars(&[("ZOLA_VERSION", "latest")]);
    let (outcome, handed, _) = build_with(ZOLA_SITE, &toolchains(), None, &env);
    let reason = outcome.result.unwrap_err();
    assert!(reason.starts_with("ZOLA_VERSION is `latest`, which is not a version"), "{reason}");
    assert!(handed.is_empty(), "nothing ran");
}

#[test]
fn fetches_hugo_for_any_build_whose_variables_name_it() {
    let package = r#"{"scripts": {"build": "hugo --minify -s site"}}"#;
    let env = vars(&[("HUGO_VERSION", "0.139.0")]);
    let (outcome, handed, _) = build_with(&[("package.json", package)], &toolchains(), None, &env);
    let spec = outcome.spec.unwrap();
    assert_eq!(spec.build.toolchain.unwrap().to_string(), "Node 22.11.0 with npm and Hugo 0.139.0");
    assert_eq!(handed[1], [folder("hugo", "0.139.0"), folder("node", "22.11.0")], "the build runs on it");
    let (plain, _, _) = build_with(&[("package.json", package)], &toolchains(), None, &BTreeMap::new());
    assert_eq!(plain.spec.unwrap().build.toolchain.unwrap().program, None, "no variable, no Hugo");
}

#[test]
fn rebuilds_on_exactly_the_program_its_first_build_ran_on_whatever_the_variable_says_now() {
    let first = build_with(ZOLA_SITE, &toolchains(), None, &vars(&[("ZOLA_VERSION", "0.19.1")])).0;
    let ran = first.spec.unwrap().build.toolchain.unwrap();
    let again = build_with(ZOLA_SITE, &toolchains(), Some(&ran), &vars(&[("ZOLA_VERSION", "0.21.0")]));
    assert_eq!(again.0.spec.unwrap().build.toolchain, Some(ran));
    assert_eq!(again.1[0][0], folder("zola", "0.19.1"));
}
