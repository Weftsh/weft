//! A service at its address, on real sockets: who reaches it, what it is sent and what comes back, and when a connection
//! to it ends.

use axum::body::Body;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tower::ServiceExt;
use weft_adapter_crypto::RandomTokens;
use weft_adapter_fakes::{ManualClock, TestCa};
use weft_ports::{Http01, Tokens};
use weft_testkit::TempDir;

use super::*;
use crate::serve::tls_tests;
use crate::services::tests::{closed, nothing_reaches, write};
use crate::state::tests::once_another_has_read;
use crate::stopping::Stop;

const HOST: &str = "agents-x1.example.com";
/// `opencode:right` and `opencode:other`.
const RIGHT: &str = "authorization: Basic b3BlbmNvZGU6cmlnaHQ=\r\n";
const OTHER: &str = "authorization: Basic b3BlbmNvZGU6b3RoZXI=\r\n";

/// A service at `HOST`, opened by `password`, a database with no address, and a service that another server runs.
fn table(password: &str) -> Value {
    let address = |host: &str| json!({"host": host, "sign_in_name": "opencode", "digest": RandomTokens.digest(password)});
    let service =
        |id: &str, name: &str, server: &str| json!({"id": id, "name": name, "port": 4096, "server": server});
    let mut agents = service("svc_agents", "agents", "srv_a");
    agents["address"] = address(HOST);
    let mut far = service("svc_far", "far", "srv_b");
    far["address"] = address("far-x1.example.com");
    json!({
        "addresses": ["95.217.0.50"], "routes": [],
        "services": {
            "services": [agents, service("svc_db", "shop-db", "srv_a"), far],
            "servers": [{"id": "srv_b", "address": "10.0.0.2", "router_key": "ed25519:00"}]
        }
    })
}

fn without_services() -> Value {
    json!({"routes": []})
}

/// Reads the head of an HTTP message, in lower case; what there is of it where the connection ends.
async fn head(stream: &mut TcpStream) -> String {
    let (mut read, mut byte) = (Vec::new(), [0_u8; 1]);
    while !read.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte).await, Ok(1)) {
        read.push(byte[0]);
    }
    String::from_utf8(read).unwrap().to_ascii_lowercase()
}

/// A service that echoes on a WebSocket at `/socket`, sends one event and then no more at `/events`, hangs up at
/// `/nothing`, and answers anything else with the request it was sent, a body of five bytes with it.
async fn service() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut asked = head(&mut stream).await;
                let path = asked.split(' ').nth(1).unwrap_or_default().to_owned();
                let begins = match path.as_str() {
                    "/nothing" => return,
                    "/socket" => {
                        "101 Switching Protocols\r\nconnection: upgrade\r\nupgrade: websocket\r\n\r\n"
                    }
                    "/events" => {
                        "200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n9\r\ndata: 1\n\n\r\n"
                    }
                    _ => {
                        if asked.contains("content-length: 5") {
                            let mut body = [0; 5];
                            stream.read_exact(&mut body).await.unwrap();
                            asked.push_str(std::str::from_utf8(&body).unwrap());
                        }
                        let length = asked.len();
                        let answer = format!(
                            "HTTP/1.1 201 Created\r\nx-its: own\r\ncontent-length: {length}\r\n\r\n{asked}"
                        );
                        return stream.write_all(answer.as_bytes()).await.unwrap();
                    }
                };
                stream.write_all(format!("HTTP/1.1 {begins}").as_bytes()).await.unwrap();
                let (mut read, mut write) = stream.split();
                let _gone = tokio::io::copy(&mut read, &mut write).await;
            });
        }
    });
    port
}

struct Server {
    dir: TempDir,
    state: Arc<RouterState>,
    at: SocketAddr,
}

impl Server {
    /// A router where the service listens on `port`, and everything else named in `table` beside it.
    async fn new(port: u16) -> Self {
        let dir = TempDir::new("router-service-hosts");
        write(&dir, "routes.json", &table("right"));
        let state = Arc::new(RouterState::new(dir.path()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(crate::serving::serve_until(listener, Arc::clone(&state), Stop::never()));
        let server = Self { dir, state, at };
        server.listens(&json!({"svc_agents": port, "svc_db": port, "svc_far": port}));
        server
    }

    fn listens(&self, ports: &Value) {
        write(&self.dir, SERVICE_PORTS_FILE, &json!({ "ports": ports }));
    }

    /// The table is `table` from now on, and the router goes round, as it does every second.
    fn hears(&self, table: &Value) {
        write(&self.dir, "routes.json", table);
        self.state.report_load(0).unwrap();
    }

    fn found(&self) -> ServiceHost {
        ServiceHost::newest(&self.state, HOST).unwrap()
    }

    /// A connection to `host` that has asked `line` with `headers`, and the head of the answer.
    async fn asks(&self, line: &str, host: &str, headers: &str) -> (TcpStream, String) {
        let mut stream = TcpStream::connect(self.at).await.unwrap();
        let asked = format!("{line} HTTP/1.1\r\nhost: {host}\r\n{headers}\r\n");
        stream.write_all(asked.as_bytes()).await.unwrap();
        let answer = head(&mut stream).await;
        (stream, answer)
    }

    /// The status `line` gets at the service's host with `headers`.
    async fn status(&self, line: &str, headers: &str) -> String {
        self.asks(line, HOST, headers).await.1.split(' ').nth(1).unwrap_or_default().to_owned()
    }

    async fn socket(&self) -> TcpStream {
        let switch = format!("{RIGHT}connection: upgrade\r\nupgrade: websocket\r\n");
        let (stream, answer) = self.asks("GET /socket", HOST, &switch).await;
        assert!(answer.starts_with("http/1.1 101") && answer.contains("upgrade: websocket"), "{answer}");
        stream
    }
}

async fn echoes(stream: &mut TcpStream) {
    let mut echoed = [0; 2];
    stream.write_all(b"hi").await.unwrap();
    stream.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, b"hi");
}

#[tokio::test]
async fn whoever_the_door_lets_in_has_the_service_answer_what_they_asked_told_the_truth_of_them() {
    let server = Server::new(service().await).await;
    let headers = format!(
        "{RIGHT}connection: close\r\naccept: text/html\r\nx-forwarded-host: evil.test\r\nx-forwarded-proto: https\r\n\
         x-forwarded-for: 1.2.3.4\r\nforwarded: for=1.2.3.4\r\nx-weft-local-key: k\r\ncontent-length: 5\r\n\r\nhello"
    );
    let mut stream = TcpStream::connect(server.at).await.unwrap();
    let asked = format!("PATCH /a%20b/c?x=1&y=%2F HTTP/1.1\r\nhost: {HOST}\r\n{headers}");
    stream.write_all(asked.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    let (head, sent) = answer.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 201") && head.contains("x-its: own"), "{head}");
    assert!(head.contains("set-cookie: weft_service="), "a browser keeps it: {head}");
    assert!(
        sent.starts_with("patch /a%20b/c?x=1&y=%2f http/1.1\r\n") && sent.ends_with("\r\n\r\nhello"),
        "{sent}"
    );
    for said in [
        format!("host: {HOST}"),
        format!("x-forwarded-host: {HOST}"),
        "x-forwarded-proto: http".to_owned(),
        "x-forwarded-for: 127.0.0.1".to_owned(),
    ] {
        assert!(sent.lines().any(|line| line == said), "{said}: {sent}");
    }
    for forged in ["evil", "1.2.3.4", "x-weft-"] {
        assert!(!sent.contains(forged), "{forged}: {sent}");
    }
}

#[tokio::test]
async fn nothing_reaches_the_service_from_whoever_the_door_turns_away() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = Server::new(listener.local_addr().unwrap().port()).await;
    let switch = "connection: upgrade\r\nupgrade: websocket\r\n";
    for headers in ["", OTHER, switch] {
        for line in ["GET /", "POST /doc", "GET /socket"] {
            assert_eq!(server.status(line, headers).await, "401", "{line} {headers}");
        }
    }
    let framed = format!("{RIGHT}sec-fetch-site: same-site\r\n");
    assert_eq!(server.status("GET /", &framed).await, "403");
    nothing_reaches(&listener, "none was let in").await;
}

/// Each piece comes as it is sent, and an open connection ends with the password or the service, not before.
#[tokio::test]
async fn a_stream_and_a_websocket_go_on_until_the_password_changes_or_the_service_is_gone() {
    let server = Server::new(service().await).await;
    for change in [table("other"), without_services()] {
        server.hears(&table("right"));
        let (mut events, answer) = server.asks("GET /events", HOST, RIGHT).await;
        assert!(answer.contains("text/event-stream"), "{answer}");
        let mut event = [0; 14];
        events.read_exact(&mut event).await.unwrap();
        assert_eq!(&event, b"9\r\ndata: 1\n\n\r\n");
        let mut socket = server.socket().await;
        let mut elsewhere = table("right");
        elsewhere["services"]["services"][0]["address"]["published"] = json!(["95.217.0.50"]);
        elsewhere["services"]["services"].as_array_mut().unwrap().pop();
        server.hears(&elsewhere);
        echoes(&mut socket).await;
        server.hears(&change);
        closed(&mut socket).await;
        closed(&mut events).await;
    }
}

#[tokio::test]
async fn a_service_that_does_not_answer_is_a_503_to_whoever_is_let_in_and_the_same_401_to_the_rest() {
    let server = Server::new(service().await).await;
    let refuses = weft_testkit::closed_port();
    assert_eq!(server.status("GET /nothing", RIGHT).await, "503", "it hung up");
    for ports in [json!({"svc_agents": refuses.address().port()}), json!({})] {
        server.listens(&ports);
        let (mut stream, answer) = server.asks("GET /", HOST, &format!("{RIGHT}connection: close\r\n")).await;
        assert!(answer.starts_with("http/1.1 503"), "{answer}");
        let mut said = String::new();
        stream.read_to_string(&mut said).await.unwrap();
        assert_eq!(said.trim_end(), NOT_ANSWERING);
        assert_eq!(server.status("GET /", OTHER).await, "401");
    }
}

/// `NamesItsOwn` and `EndedGoes` (`specs/tla/ServicePorts.tla`) hold of the file and not of a look at it before.
#[tokio::test]
async fn another_program_with_the_port_of_a_service_that_went_meanwhile_is_sent_nothing() {
    let program = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = program.local_addr().unwrap().port();
    let server = Server::new(port).await;
    let found = server.found();
    assert!(found.connected(&server.state, port).await.is_some(), "while it is the service's");
    drop(program.accept().await.unwrap());
    let listens = json!({ "svc_agents": port });
    for (table, ports) in [
        (without_services(), &listens),
        (table("right"), &json!({})),
        (table("right"), &json!({"svc_agents": 1, "svc_db": port})),
        (table("other"), &listens),
    ] {
        server.hears(&table);
        server.listens(ports);
        assert!(found.connected(&server.state, port).await.is_none(), "{table} {ports}");
        closed(&mut program.accept().await.unwrap().0).await;
    }
}

#[tokio::test]
async fn whoever_has_a_password_that_changed_while_the_service_was_waited_for_is_asked_for_the_new_one() {
    let server = Server::new(1).await;
    let status = || {
        let request =
            Request::get("/").header("host", HOST).header("authorization", &RIGHT[15..RIGHT.len() - 2]);
        unopened(&server.state, HOST, request.body(Body::empty()).unwrap(), NOT_ANSWERING).status()
    };
    assert_eq!(status(), StatusCode::SERVICE_UNAVAILABLE);
    server.hears(&table("other"));
    assert_eq!(status(), StatusCode::UNAUTHORIZED);
    server.hears(&without_services());
    assert_eq!(status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn a_service_has_500_connections_open_at_once_and_the_next_is_told_so() {
    let server = Server::new(service().await).await;
    let hosts = &server.state.service_hosts;
    let mut socket = server.socket().await;
    let mut places: Vec<_> = (1..500).map(|_| hosts.place("svc_agents").unwrap()).collect();
    assert_eq!(server.status("GET /", RIGHT).await, "503", "the WebSocket has the last one");
    assert_eq!(server.status("GET /", "").await, "401");
    assert!(hosts.place("svc_db").is_some(), "another service has its own");
    echoes(&mut socket).await;
    places.pop();
    assert_eq!(server.status("GET /", RIGHT).await, "201");
    drop((places, socket));
    let free = async || {
        let _place = hosts.place("svc_db");
        hosts.places.lock().unwrap().len()
    };
    crate::comes_to::comes_to(crate::comes_to::DONE_WITHIN, "the places", free, |held| *held == 1).await;
}

#[tokio::test]
async fn a_service_without_an_address_and_one_of_another_server_are_reached_at_no_host() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = Server::new(port).await;
    let mut hosts: Vec<String> =
        ["shop-db", "svc_db", "shop-db.services.internal", "shop-db-x1.example.com", "far-x1.example.com"]
            .map(str::to_owned)
            .into();
    hosts.extend([format!("127.0.0.1:{port}"), format!("localhost:{port}"), format!("shop-db:{port}")]);
    for host in hosts {
        let (_, answer) = server.asks("GET /", &host, RIGHT).await;
        assert!(answer.starts_with("http/1.1 404"), "{host}: {answer}");
    }
    nothing_reaches(&listener, "no host leads there").await;
}

/// `ListedNeverClosed` and `StrangersClosed` (`specs/tla/TableLooks.tla`), for a service's host and its password.
#[test]
fn a_service_a_change_another_caller_is_reading_adds_is_waited_for_and_its_old_password_opens_nothing() {
    let dir = TempDir::new("router-service-hosts-looks");
    write(&dir, "routes.json", &without_services());
    let state = RouterState::new(dir.path());
    let look = || ServiceHost::newest(&state, HOST);
    assert_eq!(look(), None);
    write(&dir, "routes.json", &table("right"));
    let found = once_another_has_read(&state, look).unwrap();
    write(&dir, "routes.json", &table("other"));
    assert_ne!(once_another_has_read(&state, look).unwrap().address.digest, found.address.digest);
    write(&dir, "routes.json", &without_services());
    assert_eq!(once_another_has_read(&state, look), None);
}

#[tokio::test]
async fn it_has_a_certificate_for_as_long_as_it_is_there_and_plain_http_is_sent_to_https_before_any_password()
{
    let (dir, authority) = (TempDir::new("router-service-hosts-tls"), Arc::new(TestCa::new().unwrap()));
    write(&dir, "routes.json", &table("right"));
    let state = tls_tests::state(&dir, Arc::clone(&authority), &Arc::new(ManualClock::at(0)));
    let certificates = Arc::clone(state.certificates.as_ref().unwrap());
    certificates.put("abc", "abc.thumbprint");
    let plain = async |path: &str| {
        let request = Request::get(path).header("host", HOST).body(Body::empty()).unwrap();
        let answer = crate::router(Arc::clone(&state)).oneshot(request).await.unwrap();
        let to = answer.headers().get("location").map(|to| to.to_str().unwrap().to_owned());
        assert!(!answer.headers().contains_key("www-authenticate"), "{path}");
        (answer.status().as_u16(), to)
    };
    let sent_on = (308, Some(format!("https://{HOST}/a?b=c")));
    assert_eq!(plain("/a?b=c").await, sent_on, "with no certificate yet");
    state.issue_certificates().await;
    assert_eq!(authority.issued(), [HOST], "none for a service that another server runs");
    assert_eq!(plain("/a?b=c").await, sent_on);
    assert_eq!(plain("/.well-known/acme-challenge/abc").await, (200, None));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(crate::https::serve(listener, Arc::clone(&state), certificates));
    let answer = tls_tests::https_get(at, HOST, &authority.root_pem()).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 401") && answer.contains("www-authenticate"), "{answer}");

    let hosts = |table: Value| RouterState::tls_hosts_from(&serde_json::from_value(table).unwrap());
    assert_eq!(hosts(table("right")), [HOST]);
    assert!(hosts(without_services()).is_empty(), "let go of as an app's is, once it runs out");
}
