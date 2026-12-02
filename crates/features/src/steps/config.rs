//! `vercel-config.feature`: deploy configuration read through the real adapters, precedence rules and
//! framework detection.

use cucumber::gherkin::Step;
use cucumber::{given, then, when};
use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::VercelJson;
use weft_adapter_fakes::MemoryFiles;
use weft_adapter_frameworks::PackageJson;
use weft_application::resolve_deploy;
use weft_domain::ConfigKind;
use weft_ports::ConfigSource;

use crate::world::Weft;

fn docstring(step: &Step) -> String {
    step.docstring.clone().expect("this step needs a \"\"\" block").trim().to_owned()
}

#[given(regex = r"^a repository whose vercel\.json is$")]
fn a_repository_whose_vercel_json_is(world: &mut Weft, step: &Step) {
    world.files.push(("vercel.json".to_owned(), docstring(step)));
}

#[given("its Procfile is")]
fn its_procfile_is(world: &mut Weft, step: &Step) {
    world.files.push(("Procfile".to_owned(), docstring(step)));
}

#[when("Weft reads its deploy configuration")]
fn weft_reads_its_configuration(world: &mut Weft) {
    let files: Vec<(&str, &str)> = world.files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    let sources: [&dyn ConfigSource; 2] = [&VercelJson, &Procfile];
    world.config = Some(resolve_deploy(&sources, &PackageJson, &MemoryFiles::new(&files)));
}

#[then(expr = "there is a permanent redirect from {string} to {string}")]
fn a_permanent_redirect(world: &mut Weft, source: String, destination: String) {
    let found = world
        .spec()
        .redirects
        .iter()
        .any(|r| r.source == source && r.destination == destination && r.status == 308);
    assert!(found, "{:?}", world.spec().redirects);
}

#[then(expr = "there is a rewrite from {string} to {string}")]
fn a_rewrite(world: &mut Weft, source: String, destination: String) {
    let found = world.spec().rewrites.iter().any(|r| r.source == source && r.destination == destination);
    assert!(found, "{:?}", world.spec().rewrites);
}

#[then(regex = r#"^every response gets the header "([^:]+): (.+)"$"#)]
fn every_response_gets_the_header(world: &mut Weft, name: String, value: String) {
    let found =
        world.spec().headers.iter().any(|rule| {
            rule.source == "/(.*)" && rule.headers.iter().any(|(k, v)| *k == name && *v == value)
        });
    assert!(found, "{:?}", world.spec().headers);
}

#[then(expr = "there is a cron job calling {string} on {string}")]
fn a_cron_job(world: &mut Weft, path: String, schedule: String) {
    assert!(
        world.spec().crons.iter().any(|c| c.path == path && c.schedule == schedule),
        "{:?}",
        world.spec().crons
    );
}

#[then(expr = "the build command is {string}")]
fn the_build_command_is(world: &mut Weft, command: String) {
    assert_eq!(world.spec().build.build_command.as_deref(), Some(command.as_str()));
}

#[then(expr = "there is a warning about {string} saying {string}")]
fn a_warning_saying(world: &mut Weft, key: String, text: String) {
    let found = world.spec().warnings.iter().any(|w| w.key == key && w.message.contains(&text));
    assert!(found, "{:?}", world.spec().warnings);
}

#[then(expr = "there is a warning about {string}")]
fn a_warning_about(world: &mut Weft, key: String) {
    assert!(world.spec().warnings.iter().any(|w| w.key == key), "{:?}", world.spec().warnings);
}

#[then("the configuration comes from vercel.json")]
fn it_comes_from_vercel_json(world: &mut Weft) {
    assert_eq!(world.spec().source, ConfigKind::Vercel);
}

#[then(expr = "there is a warning about the Procfile saying {string}")]
fn a_warning_about_the_procfile(world: &mut Weft, text: String) {
    let found = world.spec().warnings.iter().any(|w| w.file == "Procfile" && w.message.contains(&text));
    assert!(found, "{:?}", world.spec().warnings);
}
