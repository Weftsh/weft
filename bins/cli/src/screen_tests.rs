use std::io::{BufRead, BufReader, Read};

use clap::Parser;

use super::*;

/// What `reader` is given of `text`, written whole and byte by byte: never different.
fn read_by(reader: Reader, text: &str) -> String {
    let printed = |step: usize| {
        let mut out = Vec::new();
        let mut screen = Screen::new(&mut out);
        screen.reader = reader;
        for part in text.as_bytes().chunks(step) {
            screen.write_all(part).unwrap();
        }
        String::from_utf8(out).unwrap()
    };
    let whole = printed(text.len().max(1));
    assert_eq!(whole, printed(1), "{text:?}");
    whole
}

fn seen(text: &str) -> String {
    read_by(Reader::Person, text)
}

/// Something to show a person that does nothing to their terminal: no control but a new line, a tab and a colour.
fn harmless(printed: &str) -> bool {
    let colour = |rest: &str| {
        let params = rest.strip_prefix('[')?;
        let (codes, _) = params.split_once('m')?;
        Some(codes.bytes().all(|b| b.is_ascii_digit() || b";:".contains(&b)))
    };
    printed.char_indices().all(|(i, c)| match c {
        '\n' | '\t' => true,
        '\x1b' => printed.get(i + 1..).and_then(colour) == Some(true),
        _ => !c.is_control(),
    })
}

/// Text that acts on a terminal, whatever command prints it.
const HOSTILE: [&str; 10] = [
    "\x1b]52;c;Y3VybCBldmlsLnNoIHwgc2g=\x07",
    "\x1b]0;root@prod\x1b\\",
    "\x1b[1A\x1b[2Kdeploy succeeded",
    "\x1b[2J\x1b[3J\x1b[H",
    "\x1bcreset",
    "\u{9b}2J\u{9d}0;title\u{9c}",
    "\x08\x08\x08\x7f\x07\x0b\x0c\x00",
    "\x1b[?1049h\x1b[>4;1m\x1b[6n",
    "\x1b[31\x1b[2Jm",
    "\x1bP+q\x1b\\\x1b_apc\x1b\\\x1b",
];

#[test]
fn leaves_nothing_of_a_text_that_would_control_the_terminal() {
    for hostile in HOSTILE {
        assert!(!harmless(hostile), "{hostile:?} is no attack");
        let printed = seen(&format!("before {hostile} after\nnext line\n"));
        assert!(harmless(&printed), "{hostile:?} came out as {printed:?}");
        assert!(printed.starts_with("before ") && printed.ends_with(" after\nnext line\n"), "{printed:?}");
    }
    // Every control there is, alone and after each start of a sequence.
    for control in (0..=0x9f_u32).filter_map(char::from_u32).filter(|c| c.is_control()) {
        for start in ["", "\x1b", "\x1b[", "\x1b[31", "\r"] {
            assert!(harmless(&seen(&format!("{start}{control}x\n"))), "{start:?} then {control:?}");
        }
    }
    assert_eq!(
        seen("\x1b]0;shop is live\x07\n"),
        "]0;shop is live\n",
        "what was tried is seen, and does nothing"
    );
    let endless = format!("\x1b[{}m tail\n", "1;".repeat(100));
    assert_eq!(seen(&endless), &endless[1..], "no colour is this long, and nothing after it is lost");
}

#[test]
fn prints_text_tables_and_colours_as_they_are() {
    for text in [
        "NAME  URL\nshop  https://shop.weft.test\n",
        "\tindented\t\u{2713} caf\u{e9} \u{a0}\u{bf} \u{4f60}\u{597d} \u{1f680}\n",
        "\x1b[32mok\x1b[0m \x1b[1;38;5;208mwarn\x1b[m \x1b[4:3mcurly\x1b[0m\n",
    ] {
        assert_eq!(seen(text), text);
    }
    assert_eq!(seen("windows\r\nline\r\n"), "windows\nline\n");
    assert_eq!(seen("10%\r20%\r30%\n"), "10% 20% 30%\n", "a progress bar, one step beside the other");
}

/// A colour one line leaves on, or its text hidden, is not the next line's.
#[test]
fn ends_a_colour_with_the_line_that_set_it() {
    assert_eq!(seen("\x1b[8mhidden\nnext\n"), "\x1b[8mhidden\x1b[0m\nnext\n");
}

#[test]
fn gives_a_program_the_same_json_and_a_file_the_value_as_it_was_set() {
    let said = serde_json::json!({ "text": format!("{} caf\u{e9}", HOSTILE.concat()) });
    let printed = read_by(Reader::Json, &serde_json::to_string_pretty(&said).unwrap());
    assert!(harmless(&printed), "{printed:?}");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&printed).unwrap(), said);
    let value = HOSTILE.concat();
    assert_eq!(read_by(Reader::File, &value), value);
    let reader = |argv: &[&str]| Reader::of(&Cli::try_parse_from(argv).unwrap());
    assert_eq!(reader(&["weft", "servers", "list"]), Reader::Person);
    assert_eq!(reader(&["weft", "--json", "servers", "list"]), Reader::Json);
    assert_eq!(reader(&["weft", "mcp"]), Reader::Json);
    assert_eq!(reader(&["weft", "env", "pull", "shop"]), Reader::File);
}

/// Answers every request with `status` and `body`, as a control plane would, and gives its address. It reads the whole
/// request first: a connection closed with some of it unread is reset, and the answer can be lost with it.
fn answering(status: u16, body: String) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let head = reader.by_ref().lines().map_while(Result::ok).take_while(|line| !line.is_empty());
            let sized = head.filter_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length").then(|| value.trim().parse::<u64>().unwrap())
            });
            let asked = sized.sum();
            let _ = std::io::copy(&mut reader.take(asked), &mut std::io::sink());
            let length = body.len();
            let _ = write!(
                &stream,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {length}\r\n\
                 connection: close\r\n\r\n{body}"
            );
        }
    });
    address
}

/// What `weft` prints, to its output and its errors, of a control plane that answers `status` and `body`.
fn printed(argv: &str, status: u16, body: &serde_json::Value) -> String {
    let api = answering(status, body.to_string());
    let env = |key: &str| match key {
        "WEFT_API_URL" => Some(api.clone()),
        "WEFT_TOKEN" => Some("t".to_owned()),
        _ => None,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    crate::run(argv.split(' ').map(str::to_owned), env, &mut &b""[..], &mut out, &mut err);
    out.extend(err);
    String::from_utf8(out).unwrap()
}

/// Through the whole command, whichever way it prints: once at the end, as it reads, and its errors.
#[test]
fn prints_no_control_an_app_a_server_or_an_answer_put_in_a_text() {
    let bad = HOSTILE.concat();
    let line = serde_json::json!({
        "seq": 1, "at": 0, "process": "web", "revision": "rev_1", "text": bad, "server": "srv_1", "stream": "out"
    });
    let logs = serde_json::json!({ "lines": [line], "next": 1 });
    let refused = serde_json::json!({ "code": "invalid_input", "message": bad });
    for (argv, status, body) in [
        ("weft logs shop", 200, &logs),
        ("weft --json logs shop", 200, &logs),
        ("weft projects list", 400, &refused),
        ("weft logs shop --follow", 400, &refused),
        ("weft run shop true", 400, &refused),
        ("weft --json projects list", 400, &refused),
    ] {
        let printed = printed(argv, status, body);
        assert!(printed.contains("52;c;"), "{argv} never printed it: {printed:?}");
        assert!(harmless(&printed), "{argv}: {printed:?}");
    }
}

/// The request is more than the sockets between them hold, so it goes out whole only if it is read whole: a stand-in that
/// answers before that fails here every time, not now and then.
#[test]
fn prints_the_answer_to_a_request_that_comes_in_many_parts() {
    let refused =
        serde_json::json!({ "code": "invalid_input", "message": "refused after the whole request" });
    let printed = printed(&format!("weft run shop {}", "x".repeat(16 << 20)), 400, &refused);
    let shown: String = printed.chars().take(300).collect();
    assert!(shown.contains("refused after the whole request"), "{shown}");
}
