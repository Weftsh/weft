use weft_ports::SignatureCheck as _;

use super::*;

#[test]
fn says_its_routers_key_made_once_in_its_data_folder() {
    let dir = weft_testkit::TempDir::new("agent-router-key");
    let client = Client::new("http://127.0.0.1:1", "token", "srv_1", (None, None), None, dir.path());
    let said = client.hello().router_key.unwrap();
    assert!(said.starts_with("ed25519:") && said.len() == 8 + 64, "{said}");
    assert!(dir.path().join(weft_contracts::ROUTER_KEY_FILE).exists());
    let again = Client::new("http://127.0.0.1:1", "token", "srv_1", (None, None), None, dir.path());
    assert_eq!(again.hello().router_key, Some(said), "the same key after a restart");
}

#[test]
fn says_no_key_where_it_cannot_keep_one() {
    let dir = weft_testkit::TempDir::new("agent-router-key-none");
    let not_a_folder = dir.path().join("file");
    std::fs::write(&not_a_folder, "").unwrap();
    let client = Client::new("http://127.0.0.1:1", "token", "srv_1", (None, None), None, &not_a_folder);
    assert_eq!(client.hello().router_key, None);
}

#[test]
fn signs_every_call_with_its_method_path_body_and_key() {
    let dir = weft_testkit::TempDir::new("agent-signed-calls");
    let listener = std::net::TcpListener::bind(("127.0.0.1", weft_testkit::free_port())).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let caught = std::thread::spawn(move || one_request(&listener));
    let client = Client::new(&base, "wsa1.key", "srv_1", (None, None), None, dir.path());
    client.renew("job_1").unwrap();
    let (line, headers, body) = caught.join().unwrap();
    assert_eq!(line, "POST /v1/agent/jobs/job_1/renew HTTP/1.1");
    let signature = weft_domain::call_key::CallSignature::read(&headers["x-weft-call-signature"]).unwrap();
    let body_sha256 = weft_adapter_crypto::sha256_hex(&body);
    let call = |path| weft_domain::call_key::Call {
        method: "POST",
        path,
        at_ms: signature.at_ms,
        body_sha256: &body_sha256,
        authorization: "Bearer wsa1.key",
    };
    let (key, check) = (&headers["x-weft-call-key"], weft_adapter_crypto::Ed25519Check);
    assert!(check.verify(key, &call("/v1/agent/jobs/job_1/renew").message(), &signature.signature));
    assert!(!check.verify(key, &call("/v1/agent/jobs/job_2/renew").message(), &signature.signature));
    assert_eq!(headers["authorization"], "Bearer wsa1.key");
}

/// The first request `listener` is sent, answered `{}`: its request line, its headers by lowercase name, its body.
fn one_request(
    listener: &std::net::TcpListener,
) -> (String, std::collections::BTreeMap<String, String>, Vec<u8>) {
    use std::io::{BufRead as _, Read as _, Write as _};
    let (stream, _) = listener.accept().unwrap();
    let mut reader = std::io::BufReader::new(&stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let mut headers = std::collections::BTreeMap::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        let Some((name, value)) = header.trim_end().split_once(':') else { break };
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    let mut body = vec![0; headers["content-length"].parse().unwrap()];
    reader.read_exact(&mut body).unwrap();
    (&stream).write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}").unwrap();
    (line.trim_end().to_owned(), headers, body)
}
