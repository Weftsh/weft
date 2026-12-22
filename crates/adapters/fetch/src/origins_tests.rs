use std::net::Ipv4Addr;

use http_body_util::Empty;
use weft_testkit::image_fetcher::serve_canned;

use super::*;

const LOCAL: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn run(test: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(test);
}

/// What `origins` is answered by the site at `url`.
async fn asked(origins: &Origins<Empty<Bytes>>, url: &str) -> Result<u16, OriginError> {
    let url = RemoteUrl::parse(url).unwrap();
    let request = Request::get(url.path.clone()).body(Empty::new()).unwrap();
    origins.ask(&url, request).await.map(|answer| answer.status().as_u16())
}

/// By its address or by a name that resolves to it: this machine, a private network, a cloud's metadata service.
#[test]
fn asks_nothing_at_an_address_that_is_not_public() {
    run(async {
        let base = serve_canned();
        let port: u16 = base.rsplit(':').next().unwrap().parse().unwrap();
        let origins = Origins::new(vec![port]).unwrap();
        for host in ["127.0.0.1", "localhost", "10.0.0.1", "169.254.169.254"] {
            let refused = asked(&origins, &format!("http://{host}:{port}/ok.png")).await;
            assert_eq!(refused, Err(OriginError::NotPublic), "{host}");
        }
    });
}

/// The server's own public address, which may reach every app's port on it, stands in here as one a test trusts.
#[test]
fn asks_this_servers_own_address_only_where_its_router_serves() {
    run(async {
        let base = serve_canned();
        let port: u16 = base.rsplit(':').next().unwrap().parse().unwrap();
        let with = |served_on| Origins::trusting(vec![LOCAL], served_on).unwrap();
        for host in ["127.0.0.1", "localhost"] {
            let url = format!("http://{host}:{port}/ok.png");
            assert_eq!(asked(&with(vec![80, 443]), &url).await, Err(OriginError::NotPublic), "{host}");
            assert_eq!(asked(&with(vec![port]), &url).await, Ok(200), "{host}, a door of the router's");
        }
    });
    assert!(is_this_server(LOCAL) && !is_this_server("198.51.100.7".parse().unwrap()));
}
