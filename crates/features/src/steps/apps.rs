//! `apps.feature`: repositories whose Procfile has a web process, run by the real agent with the process
//! runtime. The app is a small Python HTTP server, since Python is on every machine the gates run on.

use cucumber::{given, then, when};

use crate::world::Weft;

/// An HTTP server on `$PORT` that answers every GET with `<greeting> at <path>`.
fn app_answering(greeting: &str) -> String {
    format!(
        r#"import http.server, os

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = ("{greeting} at " + self.path).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), Handler).serve_forever()
"#
    )
}

pub(crate) fn app_files(greeting: &str) -> Vec<(String, String)> {
    vec![
        ("Procfile".to_owned(), "web: python3 server.py\n".to_owned()),
        ("server.py".to_owned(), app_answering(greeting)),
    ]
}

#[given(regex = r#"^the repository (\S+) is an app that answers "([^"]+)"$"#)]
fn an_app_that_answers(world: &mut Weft, repo: String, greeting: String) {
    world.repository = Some((repo, app_files(&greeting)));
}

#[when(regex = r#"^the repository \S+ changes to answer "([^"]+)"$"#)]
fn the_app_changes(world: &mut Weft, greeting: String) {
    let files = app_files(&greeting);
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    world.source.as_ref().expect("no server is connected").commit(&files);
}

/// Counts the processes the server runs for a project: the process runtime keeps a record of each one
/// until it stops it.
#[then(regex = r"^the server runs (no|one|two) process(?:es)? for (\S+)$")]
async fn processes_for(world: &mut Weft, count: String, name: String) {
    let expected = ["no", "one", "two"].iter().position(|word| *word == count).unwrap();
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&state.team, &name).await.unwrap();
    let run = world.agent_data.as_ref().expect("no server is connected").path().join("run");
    let records: Vec<String> = std::fs::read_dir(run)
        .unwrap()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with(&format!("{}.", project.id)) && name.ends_with(".pid"))
        .collect();
    assert_eq!(records.len(), expected, "{records:?}");
}

#[given(regex = r#"^the repository (\S+) is an app whose web process says "([^"]+)" and exits$"#)]
fn an_app_that_exits(world: &mut Weft, repo: String, message: String) {
    let files = vec![("Procfile".to_owned(), format!("web: echo '{message}' >&2; exit 1\n"))];
    world.repository = Some((repo, files));
}

#[given(regex = r#"^the repository (\S+) is an app whose release command says "([^"]+)" and exits$"#)]
fn an_app_whose_release_fails(world: &mut Weft, repo: String, message: String) {
    let mut files = app_files("unreachable");
    files[0].1 = format!("web: python3 server.py\nrelease: echo '{message}' >&2; exit 1\n");
    world.repository = Some((repo, files));
}
