//! The routing half of `vercel-config.feature`: a request through the routes of the repository's config.

use cucumber::{given, then, when};
use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::VercelJson;
use weft_adapter_fakes::MemoryFiles;
use weft_application::resolve_config;
use weft_domain::{RouteOutcome, RouteRequest, RouteTable};
use weft_ports::ConfigSource;

use crate::world::Weft;

#[given(expr = "the build produced the file {string}")]
fn the_build_produced(world: &mut Weft, path: String) {
    world.built.push(path);
}

#[when(expr = "a request for {string} arrives")]
fn a_request_arrives(world: &mut Weft, path: String) {
    let files: Vec<(&str, &str)> = world.files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    let sources: [&dyn ConfigSource; 2] = [&VercelJson, &Procfile];
    let spec = resolve_config(&sources, &MemoryFiles::new(&files)).unwrap().unwrap();
    let table = RouteTable::compile(&spec).unwrap();
    let request =
        RouteRequest { path: &path, host: "shop.weft.test", headers: &[], cookies: &[], query: &[] };
    world.resolution = Some(table.resolve(&request, |p| world.built.iter().any(|b| b == p)));
}

fn outcome(world: &Weft) -> &RouteOutcome {
    &world.resolution.as_ref().expect("no request in this scenario").outcome
}

#[then(expr = "it is redirected to {string} with status {int}")]
fn it_is_redirected(world: &mut Weft, location: String, status: u16) {
    assert_eq!(outcome(world), &RouteOutcome::Redirect { location, status });
}

#[then(expr = "it is rewritten to {string}")]
fn it_is_rewritten(world: &mut Weft, destination: String) {
    assert_eq!(outcome(world), &RouteOutcome::Rewrite { destination });
}

#[then("it is served as it is")]
fn it_is_served(world: &mut Weft) {
    assert_eq!(outcome(world), &RouteOutcome::Serve);
}

#[then(regex = r#"^the response carries "([^:]+): (.+)"$"#)]
fn the_response_carries(world: &mut Weft, name: String, value: String) {
    let headers = &world.resolution.as_ref().expect("no request in this scenario").headers;
    assert!(headers.iter().any(|(k, v)| *k == name && *v == value), "{headers:?}");
}
