//! `weft login` whole, against a stand-in control plane and a browser that comes back with what each would bring.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::JoinHandle;

use weft_contracts::{ApiError, CliCodeUse, ErrorCode};
use weft_reach::Trust;

use super::{Signed, login};

/// The control plane's side of one request: its address, then what it was asked, its head and its body.
fn control_plane(status: &'static str, answer: &'static str) -> (String, JoinHandle<(String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut head).unwrap(), 0, "cut off: {head}");
        }
        let head = head.to_ascii_lowercase();
        let length = head.split_once("content-length: ").unwrap().1.lines().next().unwrap();
        let mut body = vec![0; length.trim().parse().unwrap()];
        reader.read_exact(&mut body).unwrap();
        let sized = format!("content-length: {}\r\nconnection: close", answer.len());
        write!(stream, "HTTP/1.1 {status}\r\n{sized}\r\n\r\n{answer}").unwrap();
        (head, String::from_utf8(body).unwrap())
    });
    (api, asked)
}

/// `weft login` against `api`: the page it says to open, and how it ends.
fn signing_in(api: &str) -> (String, JoinHandle<Result<Signed, ApiError>>) {
    let (said, mut out) = std::io::pipe().unwrap();
    let to = api.to_owned();
    let ends = std::thread::spawn(move || login(&to, Trust::default(), false, &mut out));
    let page = BufReader::new(said).lines().map(Result::unwrap).find(|line| line.contains(api)).unwrap();
    (page.trim().to_owned(), ends)
}

fn query(url: &str, name: &str) -> String {
    let fields = url.split_once('?').unwrap().1.split('&');
    fields.filter_map(|field| field.split_once('=')).find(|(k, _)| *k == name).unwrap().1.to_owned()
}

/// The browser coming back to the CLI that `page` was opened by, with `bringing` beside its state: the page it is shown.
pub(crate) fn come_back(page: &str, bringing: &str) -> String {
    let port: u16 = query(page, "port").parse().unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let state = query(page, "state");
    write!(stream, "GET /callback?state={state}&{bringing} HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n").unwrap();
    let mut shown = String::new();
    stream.read_to_string(&mut shown).unwrap();
    shown
}

#[test]
fn exchanges_the_code_the_browser_brings_with_a_verifier_the_browser_never_saw() {
    let answer = r#"{"login":"octocat","token":"wbt_1","expires_at":7776001000,"days":90}"#;
    let (api, asked) = control_plane("200 OK", answer);
    let (page, ends) = signing_in(&api);
    let shown = come_back(&page, "login=octocat&code=the-code");
    assert!(shown.contains("Signed in as octocat"), "{shown}");
    let signed = ends.join().unwrap().unwrap();
    assert_eq!((signed.login.as_str(), signed.token.as_str()), ("octocat", "wbt_1"));
    assert_eq!((signed.expires_at, signed.days), (Some(7_776_001_000), Some(90)));
    let (head, body) = asked.join().unwrap();
    assert!(head.starts_with("post /v1/auth/cli/token http/1.1\r\n"), "{head}");
    assert!(!head.contains("authorization"), "it has no token yet: {head}");
    let sent: CliCodeUse = serde_json::from_str(&body).unwrap();
    assert_eq!(sent.code, "the-code");
    assert!(!page.contains(&sent.verifier));
    assert_eq!(query(&page, "challenge"), weft_adapter_crypto::pkce_challenge(&sent.verifier));
}

#[test]
fn says_why_the_control_plane_refused_the_code() {
    let answer =
        r#"{"code":"unauthorized","message":"the browser's answer ran out: run `weft login` again"}"#;
    let (api, asked) = control_plane("401 Unauthorized", answer);
    let (page, ends) = signing_in(&api);
    come_back(&page, "login=octocat&code=the-code");
    let error = ends.join().unwrap().err().unwrap();
    assert_eq!(error.code, ErrorCode::Unauthorized);
    assert!(error.message.contains("ran out"), "{}", error.message);
    asked.join().unwrap();
}

/// One from before the code ignores the challenge, and its browser brings the token.
#[test]
fn an_older_control_plane_still_signs_it_in() {
    let (page, ends) = signing_in("http://127.0.0.1:1");
    come_back(&page, "login=octocat&token=wbt_2&expires_at=7776001000&days=90");
    let signed = ends.join().unwrap().unwrap();
    assert_eq!((signed.token.as_str(), signed.days), ("wbt_2", Some(90)));
}
