//! The routing half of `vercel-config.feature`: a request through the routes of the repository's config.

use cucumber::{given, then, when};
use weft_adapter_fakes::MemoryFiles;
use weft_application::resolve_config;
use weft_domain::{RouteOutcome, RouteRequest, RouteTable};

use crate::world::Weft;

#[given(expr = "the build produced the file {string}")]
fn the_build_produced(world: &mut Weft, path: String) {
    world.built.push(path);
}

#[given(expr = "the project's variable {string} is {string}")]
fn the_projects_variable(world: &mut Weft, name: String, value: String) {
    world.variables.insert(name, value);
}

#[when(expr = "a request for {string} arrives")]
fn a_request_arrives(world: &mut Weft, path: String) {
    request(world, &path, &[]);
}

#[when(expr = "a request for {string} arrives with the cookie {string}")]
fn a_request_arrives_with_a_cookie(world: &mut Weft, path: String, cookie: String) {
    let (name, value) = cookie.split_once('=').expect("a cookie is name=value");
    request(world, &path, &[(name.to_owned(), value.to_owned())]);
}

fn request(world: &mut Weft, path: &str, cookies: &[(String, String)]) {
    let files: Vec<(&str, &str)> = world.files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    let spec = resolve_config(&super::config::SOURCES, &MemoryFiles::new(&files)).unwrap().unwrap();
    // The router is handed only the variables the routes list, as the agent keeps them (decision 0154).
    let table = RouteTable::compile_with(&spec, &spec.route_env(&world.variables)).unwrap();
    let request = RouteRequest { path, host: "shop.weft.test", headers: &[], cookies, query: &[] };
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
