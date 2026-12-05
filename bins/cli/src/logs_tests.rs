use std::io::{BufReader, Cursor, Read};

use weft_contracts::{ErrorCode, WholeLogLink, WholeLogLinks};

use super::{merge, whole_log};

fn body(text: &str) -> BufReader<Box<dyn Read>> {
    BufReader::new(Box::new(Cursor::new(text.as_bytes().to_vec())))
}

fn links(servers: &[&str]) -> WholeLogLinks {
    let links = servers
        .iter()
        .map(|server| WholeLogLink {
            server: (*server).to_owned(),
            url: format!("https://{server}.weft.test/.weft/logs?grant=g"),
            expires_at: 1,
        })
        .collect();
    WholeLogLinks { links }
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
    let open = |url: &str| -> Result<Box<dyn Read>, String> {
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

#[test]
fn prints_the_links_as_json_and_reads_none_of_them() {
    let open = |_: &str| -> Result<Box<dyn Read>, String> { panic!("read a link it was to print") };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    whole_log("shop", links(&["srv_a"]), true, &open, &mut out, &mut err).unwrap();
    let printed: WholeLogLinks = serde_json::from_slice(&out).unwrap();
    assert_eq!(printed, links(&["srv_a"]));
}

#[test]
fn says_so_when_no_server_keeps_any() {
    let open = |_: &str| -> Result<Box<dyn Read>, String> { Ok(Box::new(Cursor::new(Vec::new()))) };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let error = whole_log("shop", links(&[]), false, &open, &mut out, &mut err).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert!(error.message.contains("no server routes an app of shop"), "{}", error.message);
}
