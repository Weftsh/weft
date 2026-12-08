//! The repositories `builds.feature` deploys: each a fixture standing in for GitHub, with the files a scenario names.

use crate::world::Weft;
use cucumber::given;

#[given(regex = r#"^the repository (\S+) builds with "([^"]+)"$"#)]
fn the_repository_builds_with(world: &mut Weft, repo: String, command: String) {
    let config = serde_json::json!({ "buildCommand": command }).to_string();
    world.repository = Some((repo, vec![("vercel.json".to_owned(), config)]));
}

#[given(regex = r#"^the repository (\S+) builds with "([^"]+)" into "([^"]+)"$"#)]
fn the_repository_builds_into(world: &mut Weft, repo: String, command: String, output: String) {
    let config = serde_json::json!({ "buildCommand": command, "outputDirectory": output }).to_string();
    world.repository = Some((repo, vec![("vercel.json".to_owned(), config)]));
}

#[given(regex = r"^the repository (\S+) holds nothing but a README$")]
fn the_repository_holds_a_readme(world: &mut Weft, repo: String) {
    world.repository = Some((repo, vec![("README.md".to_owned(), "# site\n".to_owned())]));
}

#[given(regex = r#"^the repository (\S+) has a site in "([^"]+)" that builds "([^"]+)" into "([^"]+)"$"#)]
fn a_site_in_a_directory(world: &mut Weft, repo: String, dir: String, page: String, output: String) {
    let build = format!("mkdir -p {output} && echo '{page}' > {output}/index.html");
    let config = serde_json::json!({ "buildCommand": build, "outputDirectory": output }).to_string();
    // At the repository's root, a config that would build something else: the project must not use it.
    let decoy = serde_json::json!({ "buildCommand": "echo 'built from the root' >&2; exit 1" }).to_string();
    world.repository =
        Some((repo, vec![("vercel.json".to_owned(), decoy), (format!("{dir}/vercel.json"), config)]));
}

/// A site whose build runs a program the install put in its workspace's `node_modules/.bin`, two folders up, as a
/// package manager installs a monorepo's dependencies at its top; the build names it alone, as Vercel lets it.
#[given(
    regex = r#"^the repository (\S+) has a site in "([^"]+)" whose build runs "([^"]+)", which its workspace's install puts in node_modules/\.bin$"#
)]
fn a_site_running_a_dependency(world: &mut Weft, repo: String, dir: String, program: String) {
    let top = dir.split('/').map(|_| "..").collect::<Vec<_>>().join("/");
    let bin = format!("{top}/node_modules/.bin");
    let install = format!(
        "mkdir -p {bin} && printf '#!/bin/sh\\necho hello from a dependency\\n' > {bin}/{program} && chmod +x {bin}/{program}"
    );
    let build = format!("mkdir -p dist && {program} > dist/index.html");
    let config =
        serde_json::json!({ "installCommand": install, "buildCommand": build, "outputDirectory": "dist" });
    world.repository = Some((repo, vec![(format!("{dir}/vercel.json"), config.to_string())]));
}

#[given(regex = r"^the repository (\S+) has this vercel.json:$")]
fn the_repository_has_this_vercel_json(world: &mut Weft, step: &cucumber::gherkin::Step, repo: String) {
    let config = step.docstring.clone().expect("the step needs the file as a docstring");
    world.repository = Some((repo, vec![("vercel.json".to_owned(), config)]));
}
