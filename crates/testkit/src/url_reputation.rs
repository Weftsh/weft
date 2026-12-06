//! The `UrlReputation` contract: `weft_testkit::url_reputation_contract!((reputation, guard))`, or
//! `(async make(), run)`, where `reputation` answers as `CANNED_LISTINGS` says (`serve_canned_listings` starts a
//! Web Risk on this machine that does).

use std::io::{BufRead, BufReader, Write};

use weft_domain::reputation::Threat;
use weft_ports::UrlReputation;

/// What the reputation behind the contract lists, and for what; every other address is listed for nothing.
pub const CANNED_LISTINGS: &[(&str, &[Threat])] = &[
    ("https://phish.weft.test/", &[Threat::SocialEngineering]),
    ("https://bad.weft.test/", &[Threat::Malware, Threat::UnwantedSoftware]),
];

/// The key the canned Web Risk takes, in `x-goog-api-key`: any other is refused, 403, as Google refuses a key it does
/// not know.
pub const CANNED_KEY: &str = "canned-web-risk-key";

fn percent_decoded(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        let hex = value.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (byte, hex) {
            (b'%', Some(decoded)) => {
                out.push(decoded);
                i += 3;
            }
            _ => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Web Risk's answer to `uris:search` for `query` (its query string): `{}` when nothing is listed.
fn canned_answer(query: &str, key: &str) -> (u16, String) {
    let mut uri = String::new();
    let mut asked = Vec::new();
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        match name {
            "uri" => uri = percent_decoded(value),
            "threatTypes" => asked.push(value.to_owned()),
            _ => {}
        }
    }
    if key != CANNED_KEY {
        return (
            403,
            r#"{"error":{"code":403,"message":"API key not valid.","status":"PERMISSION_DENIED"}}"#
                .to_owned(),
        );
    }
    if asked.is_empty() || uri.is_empty() {
        return (400, r#"{"error":{"code":400,"status":"INVALID_ARGUMENT"}}"#.to_owned());
    }
    let listed: Vec<String> = CANNED_LISTINGS
        .iter()
        .filter(|(url, _)| *url == uri)
        .flat_map(|(_, threats)| threats.iter().map(|t| t.api_name()))
        .filter(|name| asked.iter().any(|a| a == name))
        .map(|name| format!("\"{name}\""))
        .collect();
    if listed.is_empty() {
        return (200, "{}".to_owned());
    }
    (
        200,
        format!(
            r#"{{"threat":{{"threatTypes":[{}],"expireTime":"2030-01-01T00:00:00Z"}}}}"#,
            listed.join(",")
        ),
    )
}

/// Starts a Web Risk on 127.0.0.1 that answers `GET /v1/uris:search` as `CANNED_LISTINGS` says, to `CANNED_KEY`
/// alone (in its header), for the life of the test process; its base URL.
pub fn serve_canned_listings() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let target = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let mut header = String::new();
            let mut key = String::new();
            while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
                if let Some((name, value)) = header.split_once(':')
                    && name.eq_ignore_ascii_case("x-goog-api-key")
                {
                    key = value.trim().to_owned();
                }
                header.clear();
            }
            let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
            let (status, body) =
                if path == "/v1/uris:search" { canned_answer(query, &key) } else { (404, "{}".to_owned()) };
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
        }
    });
    base
}

pub async fn lists_nothing_for_an_address_it_has_no_listing_for(reputation: &impl UrlReputation) {
    assert_eq!(reputation.listed("https://shop.weft.test/").await.unwrap(), Vec::<Threat>::new());
}

pub async fn says_what_an_address_is_listed_for(reputation: &impl UrlReputation) {
    for (url, threats) in CANNED_LISTINGS {
        let mut listed = reputation.listed(url).await.unwrap();
        listed.sort_unstable();
        assert_eq!(listed, threats.to_vec(), "{url}");
    }
}

pub async fn asks_about_every_address_on_its_own(reputation: &impl UrlReputation) {
    assert_eq!(reputation.listed("https://phish.weft.test/").await.unwrap(), vec![Threat::SocialEngineering]);
    assert!(reputation.listed("https://shop.weft.test/").await.unwrap().is_empty());
    assert_eq!(reputation.listed("https://phish.weft.test/").await.unwrap(), vec![Threat::SocialEngineering]);
}

#[macro_export]
macro_rules! url_reputation_contract {
    (async $make:expr, $run:path) => {
        mod url_reputation_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(url_reputation; async $make, $run;
                lists_nothing_for_an_address_it_has_no_listing_for, says_what_an_address_is_listed_for,
                asks_about_every_address_on_its_own);
        }
    };
    ($make:expr) => {
        mod url_reputation_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(url_reputation; sync $make;
                lists_nothing_for_an_address_it_has_no_listing_for, says_what_an_address_is_listed_for,
                asks_about_every_address_on_its_own);
        }
    };
}
