//! `apps.feature`: repositories whose Procfile has a web process, run by the real agent with the process
//! runtime. The app is a small Python HTTP server, since Python is on every machine the gates run on.

use std::sync::Arc;

use cucumber::{given, then, when};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::world::Weft;

/// An HTTP server on `$PORT` that answers every GET with `<greeting> at <path>`, and a request to switch to a
/// WebSocket by agreeing and echoing every byte it reads.
pub(crate) fn app_answering(greeting: &str) -> String {
    format!(
        r#"import http.server, os, time

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.headers.get("Upgrade", "").lower() == "websocket":
            self.protocol_version = "HTTP/1.1"
            self.send_response(101)
            self.send_header("Connection", "Upgrade")
            self.send_header("Upgrade", "websocket")
            self.end_headers()
            while True:
                data = self.connection.recv(64)
                if not data:
                    break
                self.connection.sendall(data)
            self.close_connection = True
            return
        if self.path.startswith("/slow"):
            time.sleep(2)
        status = int(self.path.split("/")[2]) if self.path.startswith("/status/") else 200
        body = ("{greeting} at " + self.path).encode()
        self.send_response(status)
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

#[given(regex = r#"^the repository (\S+) is an app whose platform\.json answers "([^"]+)"$"#)]
fn an_app_whose_platform_json_answers(world: &mut Weft, repo: String, greeting: String) {
    let platform = r#"{ "$schema": "https://weft.sh/schema/platform.json", "processes": { "web": "python3 server.py" } }"#;
    let files = vec![
        ("platform.json".to_owned(), platform.to_owned()),
        ("server.py".to_owned(), app_answering(&greeting)),
    ];
    world.repository = Some((repo, files));
}

#[given(regex = r#"^the repository \S+ changes to answer "([^"]+)"$"#)]
#[when(regex = r#"^the repository \S+ changes to answer "([^"]+)"$"#)]
fn the_app_changes(world: &mut Weft, greeting: String) {
    let files = app_files(&greeting);
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    world.source.as_ref().expect("no server is connected").commit(&files);
}

/// Counts the processes the server runs for a project: the process runtime keeps a record of each one
/// until it stops it.
#[then(regex = r"^the server runs (no|one|two|three) process(?:es)? for (\S+)$")]
async fn processes_for(world: &mut Weft, count: String, name: String) {
    let expected = ["no", "one", "two", "three"].iter().position(|word| *word == count).unwrap();
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&weft_domain::TeamId::first(), &name).await.unwrap();
    let run = world.agent_data.as_ref().expect("no server is connected").path().join("run");
    let records = || -> Vec<String> {
        std::fs::read_dir(&run)
            .unwrap()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.starts_with(&format!("{}.", project.id)) && name.ends_with(".pid"))
            .collect()
    };
    // A replaced process drains before it stops (decision 0035): the agent takes turns, as time passing would.
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    let since = std::time::Instant::now();
    while records().len() != expected && since.elapsed() < std::time::Duration::from_secs(10) {
        let turn = Arc::clone(&agent);
        let _ = tokio::task::spawn_blocking(move || turn.run_once()).await;
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    if records().len() != expected {
        let data = world.agent_data.as_ref().expect("no server is connected").path();
        let read = |file: &str, keys: &[&str]| -> String {
            let json = std::fs::read(data.join(file)).ok().and_then(|b| serde_json::from_slice(&b).ok());
            let json: serde_json::Value = json.unwrap_or_default();
            keys.iter().map(|key| format!("{key}: {}", json[*key])).collect::<Vec<_>>().join(", ")
        };
        let (remembered, reported) =
            (read("apps.json", &["replicas"]), read("load.json", &["peaks", "answers"]));
        panic!("{:?}; the agent remembered {remembered}; the router reported {reported}", records());
    }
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

/// A WebSocket through the router on a real connection (a switch of protocol needs one): asks to switch, then
/// sends `message` and reads what the app sends back.
#[then(expr = "a WebSocket to {string} through the router on that server carries {string} both ways")]
async fn a_websocket_carries(world: &mut Weft, url: String, message: String) {
    let state = world.router_state.clone().expect("no server is connected");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let serving = tokio::spawn(async move { axum::serve(listener, weft_router::router(state)).await });
    let url = super::hosts::scoped_url(world, &url).await;
    let (host, path) =
        url.split_once('/').map_or((url.as_str(), "/".to_owned()), |(h, p)| (h, format!("/{p}")));
    let mut socket = tokio::net::TcpStream::connect(address).await.unwrap();
    let ask = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    socket.write_all(ask.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    let mut byte = [0_u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        socket.read_exact(&mut byte).await.unwrap();
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head);
    assert!(head.starts_with("HTTP/1.1 101"), "the router did not switch: {head}");
    for _ in 0..2 {
        socket.write_all(message.as_bytes()).await.unwrap();
        let mut back = vec![0_u8; message.len()];
        socket.read_exact(&mut back).await.unwrap();
        assert_eq!(String::from_utf8_lossy(&back), message);
    }
    serving.abort();
}
