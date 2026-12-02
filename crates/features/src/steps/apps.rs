//! `apps.feature`: repositories whose Procfile has a web process, run by the real agent with the process
//! runtime. The app is a small Python HTTP server, since Python is on every machine the gates run on.

use cucumber::given;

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

#[given(regex = r#"^the repository (\S+) is an app that answers "([^"]+)"$"#)]
fn an_app_that_answers(world: &mut Weft, repo: String, greeting: String) {
    let files = vec![
        ("Procfile".to_owned(), "web: python3 server.py\n".to_owned()),
        ("server.py".to_owned(), app_answering(&greeting)),
    ];
    world.repository = Some((repo, files));
}

#[given(regex = r#"^the repository (\S+) is an app whose web process says "([^"]+)" and exits$"#)]
fn an_app_that_exits(world: &mut Weft, repo: String, message: String) {
    let files = vec![("Procfile".to_owned(), format!("web: echo '{message}' >&2; exit 1\n"))];
    world.repository = Some((repo, files));
}
