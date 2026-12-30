use std::cell::RefCell;
use std::io::{BufReader, Cursor, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use weft_contracts::{ErrorCode, RouterLink, RouterLinks};
use weft_reach::Trust;
use weft_testkit::time_that_ran::Limit;

use super::{merge, open, open_at_most, whole_log};

fn body(text: &str) -> BufReader<Box<dyn Read>> {
    BufReader::new(Box::new(Cursor::new(text.as_bytes().to_vec())))
}

fn links(servers: &[&str]) -> RouterLinks {
    let links = servers
        .iter()
        .map(|server| RouterLink {
            server: (*server).to_owned(),
            url: format!("https://{server}.weft.test/.weft/logs?grant=g"),
            expires_at: 1,
        })
        .collect();
    RouterLinks { links }
}

#[test]
fn merges_each_servers_lines_by_time_an_earlier_servers_first_at_the_same_time() {
    let a = "2026-12-02T14:00:01.000Z web a1\n2026-12-02T14:00:03.000Z web a3\n";
    let b =
        "2026-12-02T14:00:00.500Z build b0\n2026-12-02T14:00:03.000Z web b3\n2026-12-02T14:00:04.000Z web b4";
    let mut out = Vec::new();
    let failed = merge(vec![("srv_a".to_owned(), body(a)), ("srv_b".to_owned(), body(b))], &mut out);
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "2026-12-02T14:00:00.500Z build b0\n2026-12-02T14:00:01.000Z web a1\n2026-12-02T14:00:03.000Z web a3\n\
         2026-12-02T14:00:03.000Z web b3\n2026-12-02T14:00:04.000Z web b4\n"
    );
}

#[test]
fn prints_what_the_servers_that_answered_have_and_names_those_that_did_not() {
    let open = |url: &str| -> Result<Box<dyn Read + Send>, String> {
        if url.starts_with("https://srv_a.") {
            Ok(Box::new(Cursor::new(b"2026-12-02T14:00:01.000Z web hello\n".to_vec())))
        } else {
            Err("its router answered 404".to_owned())
        }
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let read = whole_log("shop", links(&["srv_a", "srv_b"]), false, &open, &mut out, &mut err);
    assert_eq!(read.unwrap_err().code, ErrorCode::Unavailable);
    assert_eq!(String::from_utf8(out).unwrap(), "2026-12-02T14:00:01.000Z web hello\n");
    assert_eq!(String::from_utf8(err).unwrap(), "srv_b: its router answered 404\n");
}

/// A server's answer, and what is done each time some of it is taken, told how much: none at its end.
struct Answer<F>(Cursor<Vec<u8>>, F);

impl<F: FnMut(usize) -> std::io::Result<()>> Read for Answer<F> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let taken = self.0.read(into)?;
        (self.1)(taken)?;
        Ok(taken)
    }
}

fn lines(minute: u8) -> String {
    let line =
        |n| format!("2026-12-02T14:{minute:02}:00.000Z web line {n} of a log longer than any buffer\n");
    (0..4_000).map(line).collect()
}

/// An app that moved from one server to the other: all it printed on the first is older, and takes longer to print than
/// a router waits for a reader that takes nothing. Here that is until the other's log has been taken, a second at most.
#[test]
fn prints_every_line_of_a_server_whose_lines_all_come_after_anothers() {
    let (all_taken, others) = sync_channel(1);
    let let_go = Arc::new(AtomicBool::new(false));
    let gone = Arc::clone(&let_go);
    let first = Answer(Cursor::new(lines(1).into_bytes()), move |taken| {
        if taken == 0 && Limit::of(Duration::from_secs(30)).recv(&others).is_err() {
            gone.store(true, Ordering::Release);
        }
        Ok(())
    });
    let then = Answer(Cursor::new(lines(2).into_bytes()), move |taken| {
        if taken == 0 {
            let _ = all_taken.try_send(());
        }
        if let_go.load(Ordering::Acquire) { Err(std::io::Error::other("cut off")) } else { Ok(()) }
    });
    let answers: RefCell<Vec<Box<dyn Read + Send>>> = RefCell::new(vec![Box::new(then), Box::new(first)]);
    let open = |_: &str| -> Result<Box<dyn Read + Send>, String> { Ok(answers.borrow_mut().pop().unwrap()) };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let read = whole_log("shop", links(&["srv_a", "srv_b"]), false, &open, &mut out, &mut err);
    assert_eq!(String::from_utf8(err).unwrap(), "");
    read.unwrap();
    assert!(String::from_utf8(out).unwrap() == lines(1) + &lines(2), "every line, oldest first");
}

#[test]
fn prints_the_links_as_json_and_reads_none_of_them() {
    let open = |_: &str| -> Result<Box<dyn Read + Send>, String> { panic!("read a link it was to print") };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    whole_log("shop", links(&["srv_a"]), true, &open, &mut out, &mut err).unwrap();
    let printed: RouterLinks = serde_json::from_slice(&out).unwrap();
    assert_eq!(printed, links(&["srv_a"]));
}

#[test]
fn says_so_when_no_server_keeps_any() {
    let open = |_: &str| -> Result<Box<dyn Read + Send>, String> { Ok(Box::new(Cursor::new(Vec::new()))) };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let error = whole_log("shop", links(&[]), false, &open, &mut out, &mut err).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert!(error.message.contains("no server routes an app of shop"), "{}", error.message);
}

/// A router that answers one request with `answer`, and says what it was asked.
fn one_answer(answer: &'static str) -> (String, std::thread::JoinHandle<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::thread::spawn(move || {
        use std::io::{BufRead, Write};
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut asked = String::new();
        while reader.read_line(&mut asked).unwrap() > 2 && !asked.ends_with("\r\n\r\n") {}
        stream.write_all(answer.as_bytes()).unwrap();
        asked
    });
    (address, asked)
}

#[test]
fn reads_a_link_through_another_address_with_its_host_when_told_to() {
    let (via, asked) = one_answer(
        "HTTP/1.1 200 OK\r\ncontent-length: 26\r\nconnection: close\r\n\r\n2026-12-02T14:00:01Z web a",
    );
    let mut body = String::new();
    open("https://shop.weft.test/.weft/logs?grant=g.s", Some(&via), &Trust::default())
        .unwrap()
        .read_to_string(&mut body)
        .unwrap();
    assert_eq!(body, "2026-12-02T14:00:01Z web a");
    let asked = asked.join().unwrap().to_ascii_lowercase();
    assert!(asked.starts_with("get /.weft/logs?grant=g.s http/1.1\r\n"), "{asked}");
    assert!(asked.contains("\r\nhost: shop.weft.test\r\n"), "{asked}");
}

/// Cut there in silence, the log would read as one that ends there, and a script would take it for the whole of it.
#[test]
fn a_log_longer_than_its_most_is_a_failure_that_says_so() {
    let (via, _) = one_answer(
        "HTTP/1.1 200 OK\r\ncontent-length: 54\r\nconnection: close\r\n\r\n\
         2026-12-02T14:00:01Z web a\n2026-12-02T14:00:02Z web b\n",
    );
    let open = |url: &str| open_at_most(url, Some(&via), &Trust::default(), 27);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let read = whole_log("shop", links(&["srv_a"]), false, &open, &mut out, &mut err);
    assert_eq!(String::from_utf8(out).unwrap(), "2026-12-02T14:00:01Z web a\n");
    assert_eq!(
        String::from_utf8(err).unwrap(),
        "srv_a: the log broke off: it sent more than the 27 bytes it may\n"
    );
    assert_eq!(read.unwrap_err().code, ErrorCode::Unavailable);
}

#[test]
fn says_what_a_router_answered_and_never_the_link() {
    let (via, _) = one_answer("HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
    let refused =
        open("https://shop.weft.test/.weft/logs?grant=g.s", Some(&via), &Trust::default()).err().unwrap();
    assert_eq!(refused, "its router answered 404");
    let unreachable =
        open("https://127.0.0.1:1/.weft/logs?grant=secret.sig", None, &Trust::default()).err().unwrap();
    assert!(!unreachable.contains("secret"), "{unreachable}");
}
