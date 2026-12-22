use std::io::{Cursor, Read};

use weft_contracts::{
    ErrorCode, FullMetrics, MetricsPoint, RouteTotals, RouterLink, RouterLinks, SlowRequest,
};
use weft_domain::MinuteTotals;

use super::{full, text};

const AT: u64 = 1_796_220_180_000;

fn links(servers: &[&str]) -> RouterLinks {
    let links = servers
        .iter()
        .map(|server| RouterLink {
            server: (*server).to_owned(),
            url: format!("https://{server}.weft.test/.weft/metrics?grant=g"),
            expires_at: 1,
        })
        .collect();
    RouterLinks { links }
}

fn totals(requests: u64, server_errors: u64) -> MinuteTotals {
    MinuteTotals {
        requests,
        ok: requests - server_errors,
        server_errors,
        p50_us: 850,
        p95_us: 12_400,
        bytes_out: requests * 512,
        ..MinuteTotals::default()
    }
}

fn answer(requests: u64, server_errors: u64, slowest_micros: u64) -> FullMetrics {
    FullMetrics {
        from: AT - 3_600_000,
        to: AT,
        step: 60_000,
        points: vec![MetricsPoint { at: AT - 60_000, totals: totals(requests, server_errors) }],
        routes: vec![RouteTotals {
            route: "/orders/:id".to_owned(),
            totals: totals(requests, server_errors),
        }],
        slowest: vec![SlowRequest {
            at: AT - 55_000,
            deployment: "rev_1".to_owned(),
            method: "GET".to_owned(),
            path: "/orders/1234".to_owned(),
            status: 503,
            micros: slowest_micros,
        }],
    }
}

fn body(metrics: &FullMetrics) -> Box<dyn Read + Send> {
    Box::new(Cursor::new(serde_json::to_vec(metrics).unwrap()))
}

#[test]
fn adds_up_each_servers_answer_for_the_period_asked() {
    let asked = std::cell::RefCell::new(Vec::new());
    let open = |url: &str| -> Result<Box<dyn Read + Send>, String> {
        asked.borrow_mut().push(url.to_owned());
        Ok(body(&if url.contains("srv_a") { answer(4, 1, 1_400_000) } else { answer(2, 0, 900) }))
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    full("shop", links(&["srv_a", "srv_b"]), 10_080, false, &open, &mut out, &mut err).unwrap();
    assert!(asked.borrow().iter().all(|url| url.ends_with("?grant=g&minutes=10080")), "{asked:?}");
    let printed = String::from_utf8(out).unwrap();
    assert!(
        printed.starts_with(
            "shop, the last 7 days, from 2 servers: 6 requests (5 2xx, 0 3xx, 0 4xx, 1 5xx), 3.0 KB sent"
        ),
        "{printed}"
    );
    assert!(printed.contains("       6      0      1    850 µs     12 ms  /orders/:id"), "{printed}");
    assert!(printed.contains("12-02 14:02:05     1.4 s     503  GET /orders/1234"), "{printed}");
    assert!(err.is_empty());
}

#[test]
fn prints_what_the_servers_that_answered_have_and_names_those_that_did_not() {
    let open = |url: &str| -> Result<Box<dyn Read + Send>, String> {
        if url.contains("srv_a") {
            Ok(body(&answer(3, 0, 10)))
        } else {
            Err("its router answered 404".to_owned())
        }
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let read = full("shop", links(&["srv_a", "srv_b"]), 60, false, &open, &mut out, &mut err);
    assert_eq!(read.unwrap_err().code, ErrorCode::Unavailable);
    assert!(String::from_utf8(out).unwrap().contains("from 1 server: 3 requests"));
    assert_eq!(String::from_utf8(err).unwrap(), "srv_b: its router answered 404\n");
}

#[test]
fn says_nothing_was_counted_only_when_a_server_was_read() {
    let open =
        |_: &str| -> Result<Box<dyn Read + Send>, String> { Err("its router answered 404".to_owned()) };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let read = full("shop", links(&["srv_a"]), 60, false, &open, &mut out, &mut err);
    assert_eq!(read.unwrap_err().code, ErrorCode::Unavailable);
    assert_eq!(String::from_utf8(out).unwrap(), "");
    assert_eq!(String::from_utf8(err).unwrap(), "srv_a: its router answered 404\n");
}

#[test]
fn prints_the_links_and_what_they_answered_as_json() {
    let open = |_: &str| -> Result<Box<dyn Read + Send>, String> { Ok(body(&answer(1, 0, 10))) };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    full("shop", links(&["srv_a"]), 60, true, &open, &mut out, &mut err).unwrap();
    let printed: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(printed["links"][0]["server"], "srv_a");
    assert_eq!(printed["metrics"]["points"][0]["totals"]["requests"], 1);
}

#[test]
fn says_when_no_server_routes_the_project_or_nothing_was_counted() {
    let open = |_: &str| -> Result<Box<dyn Read + Send>, String> { panic!("no link to read") };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let read = full("shop", links(&[]), 60, false, &open, &mut out, &mut err);
    assert_eq!(read.unwrap_err().code, ErrorCode::NotFound);
    let empty = FullMetrics::default();
    assert_eq!(
        text("blog", 1_440, 1, Some(&empty)),
        "Nothing counted for blog in the last day on its servers (1 server read)."
    );
}
