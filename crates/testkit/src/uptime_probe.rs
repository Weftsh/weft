//! The `UptimeProbe` contract: `weft_testkit::uptime_probe_contract!(async make(), run)`, where `make` gives
//! `((probe, base), guard)` and `base` is a host that answers as `canned_check` says (`serve_canned_checks` starts
//! one on this machine).

use std::io::{BufRead, BufReader, Write};

use weft_domain::{Found, UPTIME_USER_AGENT};
use weft_ports::UptimeProbe;

/// What the host behind `base` answers a check of `path` with: its status and `Location`. A check whose user
/// agent is not `UPTIME_USER_AGENT` is answered 400.
pub fn canned_check(path: &str) -> (u16, Option<&'static str>) {
    match path {
        "/" | "/agent" => (200, None),
        "/broken" => (503, None),
        "/moved" => (302, Some("/")),
        _ => (404, None),
    }
}

/// Starts a host on 127.0.0.1 that answers as `canned_check` says, for the life of the test process; its base URL.
pub fn serve_canned_checks() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let path = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let mut ours = false;
            let mut header = String::new();
            while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
                let (name, value) = header.split_once(':').unwrap_or_default();
                ours |= name.eq_ignore_ascii_case("user-agent") && value.trim() == UPTIME_USER_AGENT;
                header.clear();
            }
            let (status, location) = if ours { canned_check(&path) } else { (400, None) };
            let location = location.map_or_else(String::new, |l| format!("Location: {l}\r\n"));
            let head =
                format!("HTTP/1.1 {status} X\r\n{location}Content-Length: 2\r\nConnection: close\r\n\r\nok");
            let _ = stream.write_all(head.as_bytes());
        }
    });
    base
}

fn status(found: &Found) -> Option<u16> {
    match found {
        Found::Answered { status, .. } => Some(*status),
        Found::Failed { .. } => None,
    }
}

pub async fn finds_up_what_answers_under_500(subject: &(impl UptimeProbe, String)) {
    let (probe, base) = subject;
    let found = probe.check(&format!("{base}/")).await;
    assert_eq!(status(&found), Some(200), "{found:?}");
    assert!(found.is_up());
    let missing = probe.check(&format!("{base}/missing")).await;
    assert_eq!(status(&missing), Some(404), "a 404 is an answer: {missing:?}");
    assert!(missing.is_up());
}

pub async fn sends_the_checks_own_user_agent(subject: &(impl UptimeProbe, String)) {
    let (probe, base) = subject;
    let found = probe.check(&format!("{base}/agent")).await;
    assert_eq!(status(&found), Some(200), "the host answers 400 to any other user agent: {found:?}");
}

pub async fn finds_down_what_answers_5xx(subject: &(impl UptimeProbe, String)) {
    let (probe, base) = subject;
    let found = probe.check(&format!("{base}/broken")).await;
    assert_eq!(status(&found), Some(503), "{found:?}");
    assert!(!found.is_up());
}

pub async fn follows_no_redirect(subject: &(impl UptimeProbe, String)) {
    let (probe, base) = subject;
    let found = probe.check(&format!("{base}/moved")).await;
    assert_eq!(status(&found), Some(302), "{found:?}");
}

/// Nothing listens on port 9 here: the connection is refused, and that is no answer.
pub async fn finds_no_answer_where_nothing_listens(subject: &(impl UptimeProbe, String)) {
    let (probe, _) = subject;
    let found = probe.check("http://127.0.0.1:9/").await;
    assert!(matches!(&found, Found::Failed { why, .. } if !why.is_empty()), "{found:?}");
}

/// The attack: a project named so that its address leads into the control plane's own network.
pub async fn never_reaches_a_private_address(subject: &(impl UptimeProbe, String)) {
    let (probe, _) = subject;
    for url in ["http://10.0.0.1/", "http://169.254.169.254/latest/meta-data/", "http://192.168.1.1/"] {
        let found = probe.check(url).await;
        assert!(matches!(&found, Found::Failed { why, .. } if why.contains("private")), "{url}: {found:?}");
    }
}

#[macro_export]
macro_rules! uptime_probe_contract {
    (async $make:expr, $run:path) => {
        mod uptime_probe_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(uptime_probe; async $make, $run; finds_up_what_answers_under_500,
                sends_the_checks_own_user_agent, finds_down_what_answers_5xx, follows_no_redirect,
                finds_no_answer_where_nothing_listens, never_reaches_a_private_address);
        }
    };
    ($make:expr) => {
        mod uptime_probe_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(uptime_probe; sync $make; finds_up_what_answers_under_500,
                sends_the_checks_own_user_agent, finds_down_what_answers_5xx, follows_no_redirect,
                finds_no_answer_where_nothing_listens, never_reaches_a_private_address);
        }
    };
}
