use weft_contracts::{AgentMinute, SentLine};
use weft_ports::SignatureCheck as _;
use weft_testkit::time_that_ran::Limit;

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
fn says_it_holds_each_app_to_the_memory_it_is_told() {
    let dir = weft_testkit::TempDir::new("agent-takes-memory");
    let client = Client::new("http://127.0.0.1:1", "token", "srv_1", (None, None), None, dir.path());
    assert!(client.hello().takes_memory);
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
    let listener = weft_testkit::listener();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let caught = std::thread::spawn(move || one_request(&listener));
    let client = Client::new(&base, "wsa1.key", "srv_1", (None, None), None, dir.path());
    client.renew("job_1", Vec::new()).unwrap();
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

/// What `client` sends as its minute and its line of `ours`, this server's time, when it was last told it was `theirs`.
fn sent(ours: u64, theirs: u64) -> (u64, u64) {
    let dir = weft_testkit::TempDir::new("agent-dated");
    let listener = weft_testkit::listener();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let caught = std::thread::spawn(move || [one_request(&listener).2, one_request(&listener).2]);
    let client = Client::new(&base, "wsa1.key", "srv_1", (None, None), None, dir.path());
    client.signing.heard_at(theirs, ours);
    let (project, revision) = ("prj_1".into(), "rev_1".into());
    let minute =
        AgentMinute { project, revision, minute: ours, totals: weft_domain::MinuteTotals::default() };
    client.metrics(&[minute]).unwrap();
    let line = weft_contracts::AgentLogLine {
        project: "prj_1".to_owned(),
        revision: "rev_1".to_owned(),
        process: "access".to_owned(),
        at: ours,
        text: "12 requests".to_owned(),
    };
    client.logs(std::iter::once(SentLine::from(&line))).unwrap();
    let [minutes, lines] =
        caught.join().unwrap().map(|b| serde_json::from_slice::<serde_json::Value>(&b).unwrap());
    (minutes["minutes"][0]["minute"].as_u64().unwrap(), lines["lines"][0]["at"].as_u64().unwrap())
}

/// Ten minutes ahead, every minute it sent was one the control plane had yet to reach, which it does not keep.
#[test]
fn says_when_a_minute_was_by_the_control_planes_clock() {
    let ours = 1_800_000_000_000;
    for (theirs, kept_as) in [
        (ours - 10 * 60_000 + 7_000, ours - 10 * 60_000),
        (ours + 24 * 3_600_000, ours + 24 * 3_600_000),
        (ours - 20_000, ours),
    ] {
        let (minute, line) = sent(ours, theirs);
        assert_eq!((minute, line), (kept_as, kept_as), "this server says it is {ours}, and it is {theirs}");
        assert!(
            weft_ports::kept_metric_minutes(weft_domain::Timestamp::from_millis(theirs)).contains(&minute)
        );
    }
}

#[test]
fn sends_a_call_the_control_plane_held_back_again_once_its_wait_is_over() {
    let dir = weft_testkit::TempDir::new("agent-held-back");
    let listener = weft_testkit::listener();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let caught =
        std::thread::spawn(move || answering(&listener, &[held_back(0), held_back(0), ANSWERED.to_owned()]));
    let client = Client::new(&base, "wsa1.key", "srv_1", (None, None), None, dir.path());
    client.report_delivery("bgj_1", 1, Ok(200)).unwrap();
    let lines = caught.join().unwrap();
    assert_eq!(lines, vec!["POST /v1/agent/deliveries/bgj_1/report HTTP/1.1"; 3], "sent until it was taken");
}

/// So many of a team's deploys end at once that this one is told to wait its turn (decision 0087): the build is made,
/// and its report is sent until it is taken.
#[test]
fn reports_a_build_again_that_the_control_plane_told_to_wait_its_turn() {
    let dir = weft_testkit::TempDir::new("agent-turn");
    let listener = weft_testkit::listener();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let caught = std::thread::spawn(move || answering(&listener, &[held_back(0), ANSWERED.to_owned()]));
    let client = Client::new(&base, "wsa1.key", "srv_1", (None, None), None, dir.path());
    client.report("job_1", &Ok(()), Ending::default()).unwrap();
    assert_eq!(caught.join().unwrap(), vec!["POST /v1/agent/jobs/job_1/report HTTP/1.1"; 2]);
}

#[test]
fn gives_up_on_a_call_whose_wait_is_longer_than_it_waits() {
    let dir = weft_testkit::TempDir::new("agent-held-back-long");
    let listener = weft_testkit::listener();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let longer = again::MOST_WAITED.as_secs() + 1;
    let caught = std::thread::spawn(move || answering(&listener, &[held_back(longer)]));
    let client = Client::new(&base, "wsa1.key", "srv_1", (None, None), None, dir.path());
    let limit = Limit::of(std::time::Duration::from_secs(10));
    let error = client.renew("job_1", Vec::new()).unwrap_err();
    assert_eq!(error.code, ErrorCode::RateLimited, "{}", error.message);
    assert!(!limit.is_over(), "it did not wait");
    assert_eq!(caught.join().unwrap().len(), 1);
}

/// What the control plane answers a call past its server's rate, waiting `seconds`.
fn held_back(seconds: u64) -> String {
    let body = r#"{"code":"rate_limited","message":"too many requests from srv_1's agent"}"#;
    format!(
        "HTTP/1.1 429 Too Many Requests\r\nretry-after: {seconds}\r\ncontent-type: application/json\r\n\
         content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// An answer that takes a call.
const ANSWERED: &str = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";

/// Answers the requests `listener` is sent with `answers`, one each, in order: their request lines.
fn answering(listener: &std::net::TcpListener, answers: &[impl AsRef<str>]) -> Vec<String> {
    use std::io::{BufRead as _, Read as _, Write as _};
    answers
        .iter()
        .map(|answer| {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut length = 0;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                let Some((name, value)) = header.trim_end().split_once(':') else { break };
                if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse().unwrap();
                }
            }
            reader.read_exact(&mut vec![0; length]).unwrap();
            (&stream).write_all(answer.as_ref().as_bytes()).unwrap();
            line.trim_end().to_owned()
        })
        .collect()
}
