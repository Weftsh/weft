//! `vercel-config.feature` and `platform-json.feature`: deploy configuration read through the real adapters,
//! precedence rules and framework detection.

use cucumber::gherkin::Step;
use cucumber::{given, then, when};
use weft_adapter_config_dockerfile::Dockerfile;
use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::{PlatformJson, VercelJson};
use weft_adapter_fakes::MemoryFiles;
use weft_adapter_frameworks::PackageJson;
use weft_application::resolve_deploy;
use weft_domain::{ConfigKind, ServiceKind};
use weft_ports::ConfigError;
use weft_ports::ConfigSource;

use crate::world::Weft;

/// Every config file Weft reads before a build, in the order they win (decision 0077 for the Dockerfile).
pub(crate) const SOURCES: [&dyn ConfigSource; 4] = [&PlatformJson, &VercelJson, &Procfile, &Dockerfile];

fn docstring(step: &Step) -> String {
    step.docstring.clone().expect("this step needs a \"\"\" block").trim().to_owned()
}

#[given(regex = r"^(?:a repository whose|its) vercel\.json is$")]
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
    world.config = Some(Box::new(resolve_deploy(
        &SOURCES,
        &PackageJson,
        &MemoryFiles::new(&files),
        &Default::default(),
    )));
}

/// As the agent reads an app in a folder of its repository (a monorepo's): from that folder, seeing the folders above.
#[when(expr = "Weft reads the deploy configuration of its folder {string}")]
fn weft_reads_the_configuration_of_a_folder(world: &mut Weft, folder: String) {
    let files: Vec<(&str, &str)> = world.files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    let checkout = MemoryFiles::in_folder(&files, &folder);
    world.config = Some(Box::new(resolve_deploy(&SOURCES, &PackageJson, &checkout, &Default::default())));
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
    let cron = weft_domain::Cron::path(path, schedule);
    assert!(world.spec().crons.contains(&cron), "{:?}", world.spec().crons);
}

#[then(expr = "there is a cron job running {string} on {string}")]
fn a_command_cron_job(world: &mut Weft, command: String, schedule: String) {
    let cron = weft_domain::Cron::command(command, schedule);
    assert!(world.spec().crons.contains(&cron), "{:?}", world.spec().crons);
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

#[given(regex = r"^a repository whose platform\.json is$")]
fn a_repository_whose_platform_json_is(world: &mut Weft, step: &Step) {
    world.files.push(("platform.json".to_owned(), docstring(step)));
}

#[given(regex = r"^a repository whose platform\.json is '(.*)'$")]
fn a_repository_whose_platform_json_is_the_line(world: &mut Weft, document: String) {
    world.files.push(("platform.json".to_owned(), document));
}

#[then("the configuration comes from platform.json")]
fn it_comes_from_platform_json(world: &mut Weft) {
    assert_eq!(world.spec().source, ConfigKind::Platform);
}

#[then(expr = "the web process runs {string}")]
fn the_web_process_runs(world: &mut Weft, command: String) {
    assert_eq!(world.spec().web().map(|s| s.command.as_str()), Some(command.as_str()), "{:?}", world.spec());
}

#[then(expr = "a worker named {string} runs {string}")]
fn a_worker_runs(world: &mut Weft, name: String, command: String) {
    let found = world
        .spec()
        .services
        .iter()
        .any(|s| s.kind == ServiceKind::Worker && s.name == name && s.command == command);
    assert!(found, "{:?}", world.spec().services);
}

#[then(expr = "the release command is {string}")]
fn the_release_command_is(world: &mut Weft, command: String) {
    assert_eq!(world.spec().build.release_command.as_deref(), Some(command.as_str()));
}

#[then("there are no warnings")]
fn there_are_no_warnings(world: &mut Weft) {
    assert!(world.spec().warnings.is_empty(), "{:?}", world.spec().warnings);
}

#[then(expr = "there is no warning about {string}")]
fn no_warning_about(world: &mut Weft, key: String) {
    assert!(world.spec().warnings.iter().all(|w| w.key != key), "{:?}", world.spec().warnings);
}

#[then(expr = "there is a warning about vercel.json saying {string}")]
fn a_warning_about_vercel_json(world: &mut Weft, text: String) {
    let found = world.spec().warnings.iter().any(|w| w.file == "vercel.json" && w.message.contains(&text));
    assert!(found, "{:?}", world.spec().warnings);
}

#[then(expr = "reading it fails with {string} and {string}")]
fn reading_it_fails(world: &mut Weft, file: String, text: String) {
    match world.config.as_deref().expect("the configuration was not read") {
        Err(ConfigError::Invalid { file: named, message }) => {
            assert_eq!(*named, file, "{message}");
            assert!(message.contains(&text), "{message:?} does not say {text:?}");
        }
        Ok(spec) => panic!("it was read: {spec:?}"),
    }
}
