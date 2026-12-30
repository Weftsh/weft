use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use rustls::{ServerConnection, StreamOwned};
use weft_testkit::closing::Closing;
use weft_testkit::{TempDir, traced};

use super::*;
use crate::claimed::tests::config;
use crate::release_check::tests::{file, own_certificate};

/// The first line of each request a control plane was sent.
type Asked = Arc<Mutex<Vec<String>>>;

/// A control plane that answers `{}`, behind a certificate for `name` that Mozilla's roots do not hold: where it is, that
/// certificate as a PEM file holds one, and what it was asked.
fn control_plane_named(name: &str) -> (String, String, Asked) {
    let (config, own) = own_certificate(name);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://{}", listener.local_addr().unwrap());
    let asked = Asked::default();
    let asks = Arc::clone(&asked);
    // Ends with the test's process: it waits for the next call.
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let stream = StreamOwned::new(ServerConnection::new(Arc::clone(&config)).unwrap(), stream);
            let mut stream = BufReader::new(stream);
            let mut first = String::new();
            // An agent that does not trust the certificate leaves here.
            if stream.read_line(&mut first).is_err() || first.is_empty() {
                continue;
            }
            let (mut header, mut length) = (String::new(), 0);
            while stream.read_line(&mut header).unwrap() > 2 {
                if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                header.clear();
            }
            stream.read_exact(&mut vec![0; length]).unwrap();
            asks.lock().unwrap().push(first.trim_end().trim_end_matches(" HTTP/1.1").to_owned());
            let stream = stream.get_mut();
            stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}").unwrap();
            stream.conn.send_close_notify();
            stream.flush().unwrap();
        }
    });
    (url, own, asked)
}

fn control_plane() -> (String, String, Asked) {
    control_plane_named("127.0.0.1")
}

fn client(data: &TempDir, base: &str, roots: Option<PathBuf>) -> Client {
    let mut client = Client::new(base, "token", "srv_1", (None, None), None, data.path());
    client.trusts_too(roots);
    client
}

/// Why `client`'s claim did not arrive.
fn refusal(client: &Client) -> String {
    client.claim(Vec::new(), None, None, Vec::new()).unwrap_err().message
}

fn asked(asked: &Asked) -> Vec<String> {
    std::mem::take(&mut *asked.lock().unwrap())
}

/// #2001: the agent named the proxy's authority for its builds and releases, and never claimed any work.
#[test]
fn an_agent_claims_work_behind_a_certificate_that_only_its_named_roots_hold() {
    let data = TempDir::new("agent-roots");
    let (base, own, calls) = control_plane();
    let agent = |cert_file| {
        let config = crate::Config { cert_file, ..config(&data, &base) };
        let source = weft_adapter_fakes::FixtureSource::new("acme/shop", &[]);
        let runner = weft_adapter_fakes::ScriptedRunner::default();
        let runtime = weft_adapter_fakes::MemoryRuntime::default();
        crate::Agent::new(config, Box::new(source), Box::new(runner), Box::new(runtime)).unwrap()
    };
    let claims = |agent: &crate::Agent| agent.client.claim(Vec::new(), None, None, Vec::new());
    let claimed = claims(&agent(Some(file(&data, "proxy.pem", &own))));
    assert!(claimed.is_ok(), "{claimed:?}");
    assert_eq!(asked(&calls), ["POST /v1/agent/claim"]);
    let refused = claims(&agent(None)).unwrap_err().message;
    assert!(refused.contains("invalid peer certificate: UnknownIssuer"), "{refused}");
    assert_eq!(asked(&calls), [""; 0]);
}

/// Each way a call is made: its answer read as JSON or as it is, with a body or none, and with a time limit of its own.
#[test]
fn every_call_goes_by_the_named_roots_and_arrives_once() {
    let data = TempDir::new("agent-roots-calls");
    let (base, own, calls) = control_plane();
    let calling = |client: &Client| {
        let _ = client.claim(Vec::new(), None, None, Vec::new());
        let _ = client.routes();
        let _ = client.storage();
        let _ = client.services();
        let _ = client.folder("/v1/agent/folders/1", 10);
        let _ = client.publish_challenge("_acme-challenge.example.com", "value");
        let _ = client.take_back_challenge("_acme-challenge.example.com", "value");
        let _ = client.weft_lines(weft_contracts::weft_lines::LinesOf::Agent, "1.0.0", std::iter::empty());
    };
    calling(&client(&data, &base, Some(file(&data, "proxy.pem", &own))));
    let each = [
        "POST /v1/agent/claim",
        "GET /v1/agent/routes?server=srv_1",
        "GET /v1/agent/storage",
        "GET /v1/agent/services?server=srv_1",
        "GET /v1/agent/folders/1",
        &format!("PUT {}", weft_contracts::challenges::KEEP_ROUTE.1),
        &format!("DELETE {}", weft_contracts::challenges::TAKE_BACK_ROUTE.1),
        &format!("POST {}", weft_contracts::weft_lines::WEFT_LINES_ROUTE.1),
    ];
    assert_eq!(asked(&calls), each);
    calling(&client(&data, &base, None));
    assert_eq!(asked(&calls), [""; 0], "nothing is sent to one it does not trust");
}

#[test]
fn refuses_another_authority_and_another_name_and_says_which_file_it_went_by() {
    let data = TempDir::new("agent-roots-others");
    let (base, own, calls) = control_plane();
    let named = file(&data, "proxy.pem", &own_certificate("127.0.0.1").1);
    let one = client(&data, &base, Some(named.clone()));
    let refused = refusal(&one);
    let unknown = "invalid peer certificate: UnknownIssuer";
    let by_it = "invalid peer certificate: BadSignature";
    let both = format!("{unknown} (SSL_CERT_FILE names {}, and by it: {by_it})", named.display());
    assert!(refused.contains(&both), "{refused}");
    assert_eq!(asked(&calls), [""; 0]);
    // The operator puts the right one there: the same agent goes on with it.
    file(&data, "proxy.pem", &own);
    assert!(one.claim(Vec::new(), None, None, Vec::new()).is_ok());

    // Each by its own reason, Mozilla's first: the named file is not always what is wrong.
    let (elsewhere, own, calls) = control_plane_named("elsewhere.example");
    let named = file(&data, "elsewhere.pem", &own);
    let refused = refusal(&client(&data, &elsewhere, Some(named.clone())));
    let (mozilla, by_the_file) =
        refused.split_once(&format!(" (SSL_CERT_FILE names {}, and by it: ", named.display())).unwrap();
    assert!(mozilla.contains(unknown), "{refused}");
    assert!(by_the_file.contains("not valid for name"), "{refused}");
    assert_eq!(asked(&calls), [""; 0]);
}

/// Whoever holds the named authority can read these calls, and the file may have been named for releases alone.
#[test]
fn says_once_that_the_named_authority_is_what_calls_go_by() {
    let data = TempDir::new("agent-roots-said");
    let (base, own, _) = control_plane();
    let said = |client: &Client| {
        let calls = || (0..2).for_each(|_| drop(client.claim(Vec::new(), None, None, Vec::new())));
        let ((), events) = traced(calls);
        let warned = events.into_iter().filter(|event| event.message().contains("SSL_CERT_FILE"));
        warned.collect::<Vec<_>>()
    };
    let named = file(&data, "proxy.pem", &own);
    let one = client(&data, &base, Some(named.clone()));
    let warned = said(&one);
    let [warning] = warned.as_slice() else { panic!("one warning: {warned:?}") };
    assert_eq!(warning.level, "WARN");
    assert_eq!(warning.fields.get("file"), Some(&named.display().to_string()));
    assert!(warning.message().contains("can read these calls and change their answers"), "{warning:?}");
    assert_eq!(said(&one), [], "it said so already");

    let another = file(&data, "another.pem", &own_certificate("127.0.0.1").1);
    assert_eq!(said(&client(&data, &base, Some(another))), [], "nothing arrived by that one");
    let plain = crate::claimed::tests::answering(|_, _| (200, "{}".to_owned()));
    assert_eq!(said(&client(&data, &plain, Some(named))), [], "nothing needed it");
}

#[test]
fn a_file_it_cannot_read_stops_only_what_needs_it() {
    let data = TempDir::new("agent-roots-unread");
    let nothing = data.path().join("nothing.pem");
    let (base, _, _) = control_plane();
    let refused = refusal(&client(&data, &base, Some(nothing.clone())));
    assert!(refused.contains("invalid peer certificate: UnknownIssuer"), "{refused}");
    assert!(refused.contains(&nothing.display().to_string()), "{refused}");
    let plain = crate::claimed::tests::answering(|_, _| (200, "{}".to_owned()));
    assert!(client(&data, &plain, Some(nothing)).claim(Vec::new(), None, None, Vec::new()).is_ok());
}

/// What fails for any other reason may have arrived, and is not sent again.
#[test]
fn asks_once_where_the_certificate_was_not_what_failed() {
    let data = TempDir::new("agent-roots-once");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("https://{}", listener.local_addr().unwrap());
    let came = Asked::default();
    let comes = Arc::clone(&came);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            comes.lock().unwrap().push("one".to_owned());
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(b"HTTP/1.1 400 this is no TLS\r\n\r\n");
        }
    });
    let refused = refusal(&client(&data, &base, Some(data.path().join("nothing.pem"))));
    assert!(!refused.contains("certificate"), "{refused}");
    assert_eq!(asked(&came), ["one"]);
}

/// The shared client keeps none unless it is told to, and a handshake for each call would be paid for by every server.
#[test]
fn keeps_its_connection_for_the_next_call_with_named_roots_or_none() {
    let data = TempDir::new("agent-roots-kept");
    for roots in [None, Some(data.path().join("nothing.pem"))] {
        let plane = Closing::after(1, "{}");
        let client = client(&data, &plane.url, roots);
        assert!(client.claim(Vec::new(), None, None, Vec::new()).is_ok());
        // It is lost on the first call's connection, where one of its own would have been answered.
        let lost = refusal(&client);
        assert!(lost.contains("cannot reach the control plane"), "{lost}");
    }
}
