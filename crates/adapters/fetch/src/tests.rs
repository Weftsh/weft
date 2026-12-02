use std::net::Ipv4Addr;

use weft_testkit::image_fetcher::serve_canned;

use super::*;

fn run(test: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(test);
}

/// The contract against a host on this machine, which only this test's fetcher trusts.
async fn on_this_machine() -> ((HttpImages, String), ()) {
    let fetcher = HttpImages::trusting(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]).unwrap();
    ((fetcher, serve_canned()), ())
}

weft_testkit::image_fetcher_contract!(async on_this_machine(), run);

/// The attack the router faces: a deployment's patterns naming this server, by address or by a name that
/// resolves to it. The fetcher the router uses refuses both before sending anything.
#[test]
fn never_fetches_from_its_own_machine() {
    run(async {
        let base = serve_canned();
        let port = base.rsplit(':').next().unwrap();
        let fetcher = HttpImages::new().unwrap();
        for host in ["127.0.0.1", "localhost"] {
            let url = RemoteUrl::parse(&format!("http://{host}:{port}/ok.png")).unwrap();
            let refused = fetcher.fetch(&url, 1 << 20).await;
            assert!(matches!(refused, Err(FetchError::Private(_))), "{host}: {refused:?}");
        }
    });
}

#[test]
fn knows_the_public_internet_from_everything_else() {
    for public in ["1.1.1.1", "93.184.216.34", "2606:4700:4700::1111"] {
        assert!(is_public(public.parse().unwrap()), "{public}");
    }
    for private in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.0.1",
        "169.254.169.254",
        "100.64.0.1",
        "0.0.0.0",
        "255.255.255.255",
        "::1",
        "fd00::1",
        "fe80::1",
        "::ffff:127.0.0.1",
        "::ffff:169.254.169.254",
    ] {
        assert!(!is_public(private.parse().unwrap()), "{private}");
    }
}
