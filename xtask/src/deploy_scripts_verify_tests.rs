//! What `verify-live.sh` says of the MCP name (decision 0213), with its own curl against names that answer as Caddy may.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::Command;
use std::thread;

use super::VERIFY_LIVE;
use super::sandbox::repo_root;

/// A name that answers a call with no token `mcp` at MCP's address, and `other` at any other.
fn name(mcp: &'static str, other: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let name = format!("http://{}", listener.local_addr().expect("address"));
    thread::spawn(move || {
        for mut stream in listener.incoming().filter_map(Result::ok) {
            let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
            let asked = lines.next().unwrap_or_default();
            let length = lines
                .take_while(|line| !line.is_empty())
                .filter_map(|line| {
                    line.to_lowercase().strip_prefix("content-length: ")?.parse::<usize>().ok()
                })
                .sum::<usize>();
            assert_eq!(length, "{}".len(), "{asked}");
            let status = if asked.starts_with("POST /v1/mcp ") { mcp } else { other };
            let answer = format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            drop(stream.write_all(answer.as_bytes()));
        }
    });
    name
}

/// Whether a deploy whose MCP name is `name` is live, and what the script says of it.
fn check(name: &str) -> (bool, String) {
    let script = "set -euo pipefail; eval \"$(sed -n '/^check_mcp_name() {/,/^}/p' \"$0\")\"; check_mcp_name";
    let out = Command::new("bash")
        .args(["-c", script])
        .arg(repo_root().join(VERIFY_LIVE))
        .env("MCP_URL", name)
        .envs(["http_proxy", "all_proxy", "ALL_PROXY"].map(|proxy| (proxy, "")))
        .output()
        .expect("bash");
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success(), said)
}

#[test]
fn a_deploy_is_live_once_the_mcp_name_answers_as_mcp_does_and_the_rest_of_the_api_does_not() {
    const REFUSED: &str = "401 Unauthorized";
    const ABSENT: &str = "404 Not Found";
    let right = name(REFUSED, ABSENT);
    let (live, said) = check(&right);
    assert!(live && said.starts_with(&format!("ok: {right} answers MCP")), "{said}");
    for (mcp, other) in [
        // The name passes on the whole API, or not even MCP, or somebody is let in with no token.
        (REFUSED, REFUSED),
        (ABSENT, ABSENT),
        ("200 OK", ABSENT),
        ("502 Bad Gateway", "502 Bad Gateway"),
    ] {
        let wrong = name(mcp, other);
        let (live, said) = check(&wrong);
        assert!(
            !live && said.starts_with(&format!("FAIL: POST {wrong}/v1/mcp ")),
            "{mcp} and {other}: {said}"
        );
    }
}

/// The name has no address, nothing listens there, or what does never answers: a deploy is put back when it is not
/// live, so none of these may say so.
#[test]
fn a_deploy_is_live_where_the_mcp_name_is_not_set_up() {
    let silent = TcpListener::bind("127.0.0.1:0").expect("bind");
    let silent = format!("http://{}", silent.local_addr().expect("address"));
    for name in ["http://mcp.weft.invalid", "http://127.0.0.1:1", &silent] {
        let (live, said) = check(name);
        assert!(live && said.starts_with(&format!("not checked: {name} gave no answer")), "{said}");
    }
}
