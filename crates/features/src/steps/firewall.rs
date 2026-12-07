//! Visitors from addresses a scenario names, through the router on the connected server (decision 0056).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};

use super::builds::answer_as;
use crate::world::Weft;

/// A connection from `ip`, on a port a browser might use.
fn from(ip: &str) -> SocketAddr {
    SocketAddr::new(ip.parse().expect("an address"), 49_152)
}

#[then(regex = r#"^a visitor from (\S+) gets status (\d+) from "([^"]+)"$"#)]
async fn gets_status(world: &mut Weft, ip: String, status: u16, url: String) {
    let (got, _, body) = answer_as(world, from(&ip), &url, &[]).await;
    assert_eq!(got, status, "{body}");
}

#[then(regex = r#"^a visitor from (\S+) gets "([^"]+)" from "([^"]+)"$"#)]
async fn gets_body(world: &mut Weft, ip: String, text: String, url: String) {
    let (status, _, body) = answer_as(world, from(&ip), &url, &[]).await;
    assert_eq!((status, body), (200, text));
}

#[when(regex = r#"^a visitor from (\S+) opens "([^"]+)" (\d+) times$"#)]
async fn opens(world: &mut Weft, ip: String, url: String, times: u32) {
    for _ in 0..times {
        let (status, _, body) = answer_as(world, from(&ip), &url, &[]).await;
        assert_eq!(status, 200, "{body}");
    }
}

#[then(
    regex = r#"^a visitor from (\S+) gets status 429 from "([^"]+)", told to try again in (\d+) seconds$"#
)]
async fn told_to_wait(world: &mut Weft, ip: String, url: String, seconds: u64) {
    let (status, headers, body) = answer_as(world, from(&ip), &url, &[]).await;
    assert_eq!(status, 429, "{body}");
    let retry = headers.get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_owned);
    assert_eq!(retry, Some(seconds.to_string()));
}

#[when(regex = r"^(\d+) seconds pass$")]
fn seconds_pass(world: &mut Weft, seconds: u64) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(seconds));
}

#[then(regex = r#"^a visitor from (\S+) saying it is for (\S+) gets status (\d+) from "([^"]+)"$"#)]
async fn forged(world: &mut Weft, ip: String, claimed: String, status: u16, url: String) {
    let (got, _, body) = answer_as(world, from(&ip), &url, &[("x-forwarded-for", &claimed)]).await;
    assert_eq!(got, status, "{body}");
}

/// The router as it starts with `WEFT_TRUSTED_PROXIES` set, over the same server's builds and routes.
#[given(regex = r"^the server's router trusts the proxies at (\S+)$")]
fn trusts_proxies(world: &mut Weft, range: String) {
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    let proxies = vec![weft_domain::IpNet::parse(&range).expect("a range")];
    let mut state = weft_router::RouterState::new(data).with_trusted_proxies(proxies);
    if let Some(clock) = &world.clock {
        state = state.with_clock(Arc::clone(clock));
    }
    world.router_state = Some(Arc::new(state));
}

#[then(regex = r#"^a visitor from (\S+) through the proxy at (\S+) gets status (\d+) from "([^"]+)"$"#)]
async fn through_proxy_status(world: &mut Weft, ip: String, proxy: String, status: u16, url: String) {
    let (got, _, body) = answer_as(world, from(&proxy), &url, &[("x-forwarded-for", &ip)]).await;
    assert_eq!(got, status, "{body}");
}

#[then(regex = r#"^a visitor from (\S+) through the proxy at (\S+) gets "([^"]+)" from "([^"]+)"$"#)]
async fn through_proxy_body(world: &mut Weft, ip: String, proxy: String, text: String, url: String) {
    let (status, _, body) = answer_as(world, from(&proxy), &url, &[("x-forwarded-for", &ip)]).await;
    assert_eq!((status, body), (200, text));
}

/// A visitor at `ip` whose request Cloudflare, or someone claiming to be it, passes on from `edge`, naming them in
/// `CF-Connecting-IP` as Cloudflare does (decision 0102).
#[then(regex = r#"^a visitor from (\S+) through Cloudflare at (\S+) gets status (\d+) from "([^"]+)"$"#)]
async fn through_cloudflare_status(world: &mut Weft, ip: String, edge: String, status: u16, url: String) {
    let (got, _, body) = answer_as(world, from(&edge), &url, &[("cf-connecting-ip", &ip)]).await;
    assert_eq!(got, status, "{body}");
}

#[then(regex = r#"^a visitor from (\S+) through Cloudflare at (\S+) gets "([^"]+)" from "([^"]+)"$"#)]
async fn through_cloudflare_body(world: &mut Weft, ip: String, edge: String, text: String, url: String) {
    let (status, _, body) = answer_as(world, from(&edge), &url, &[("cf-connecting-ip", &ip)]).await;
    assert_eq!((status, body), (200, text));
}
