//! `logs.feature`: apps that print, run by the real agent, read back through `weft logs`.

use cucumber::{given, then, when};
use weft_ports::{BUILD_PROCESS, KEPT_BUILDS, NewLogLine};

use super::builds::through_the_router;
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// An app that says it listens, and prints each request it answers. `python3 -u`: a process's output is
/// read from a file, and a buffered line would never get there.
fn printing_app(on_start: &str) -> Vec<(String, String)> {
    let server = format!(
        r#"import http.server, os

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        print("GET " + self.path)
        body = b"ok"
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

{on_start}
http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), Handler).serve_forever()
"#
    );
    vec![("Procfile".to_owned(), "web: python3 -u server.py\n".to_owned()), ("server.py".to_owned(), server)]
}

#[given(regex = r"^the repository (\S+) is an app that logs each request$")]
fn an_app_that_logs(world: &mut Weft, repo: String) {
    world.repository = Some((repo, printing_app(r#"print("listening on " + os.environ["PORT"])"#)));
}

#[given(regex = r"^the repository (\S+) is an app that prints its (\S+) variable$")]
fn an_app_that_prints_a_variable(world: &mut Weft, repo: String, variable: String) {
    world.repository =
        Some((repo, printing_app(&format!(r#"print("connecting to " + os.environ["{variable}"])"#))));
}

#[given(regex = r"^the repository (\S+) is an app that prints its (\S+) variable and stops$")]
fn an_app_that_prints_a_variable_and_stops(world: &mut Weft, repo: String, variable: String) {
    let server =
        format!("import os\nprint(\"connecting to \" + os.environ[\"{variable}\"])\nraise SystemExit(1)\n");
    let files = vec![
        ("Procfile".to_owned(), "web: python3 -u server.py\n".to_owned()),
        ("server.py".to_owned(), server),
    ];
    world.repository = Some((repo, files));
}

#[when(expr = "the router on that server is asked for {string}")]
async fn the_router_is_asked(world: &mut Weft, url: String) {
    assert_eq!(through_the_router(world, &url).await.0, 200);
}

#[then(regex = r#"^`(weft logs [^`]+)` shows "([^"]+)" from "([^"]+)"$"#)]
pub(super) async fn the_logs_show(world: &mut Weft, command: String, text: String, process: String) {
    let outcome = weft(world, &command, TOKEN).await;
    let found = outcome.stdout.lines().any(|line| line.contains(&text) && line.contains(&process));
    assert!(found, "no line from {process} with {text:?} in: {}{}", outcome.stdout, outcome.stderr);
}

/// `weft deployments logs shop <id>` for the newest deployment.
async fn latest_build_log(world: &mut Weft) -> String {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    let latest = state.deployments().list(&project.id).await.unwrap().revisions.remove(0);
    let outcome = weft(world, &format!("weft deployments logs shop {}", latest.id), TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    outcome.stdout
}

/// What a project's deploys do in time: only the logs of its newest builds are kept, and the others' lines go.
#[when(regex = r"^shop's (\d+) newest build logs are of other builds$")]
async fn the_newest_build_logs_are_of_others(world: &mut Weft, builds: usize) {
    assert_eq!(builds, KEPT_BUILDS, "how many builds' logs a project keeps");
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    let now = state.clock.now();
    let line = |n| NewLogLine {
        revision: format!("rev_other_{n}"),
        process: BUILD_PROCESS.to_owned(),
        at: now,
        text: "built".to_owned(),
    };
    state.logs().record(&project.id, (0..builds).map(line).collect(), now).await.unwrap();
}

#[then(expr = "the latest deployment's build log shows {string}")]
async fn the_build_log_shows(world: &mut Weft, text: String) {
    let log = latest_build_log(world).await;
    assert!(log.contains(&text), "{text:?} is not in the build log:\n{log}");
}

#[then(expr = "the latest deployment's build log does not show {string}")]
async fn the_build_log_hides(world: &mut Weft, text: String) {
    let log = latest_build_log(world).await;
    assert!(!log.contains(&text), "{text:?} is in the build log:\n{log}");
}

#[then(expr = "`weft deployments list shop` does not say {string}")]
async fn the_list_does_not_say(world: &mut Weft, text: String) {
    let outcome = weft(world, "weft deployments list shop", TOKEN).await;
    assert!(!outcome.stdout.contains(&text), "{}", outcome.stdout);
}
