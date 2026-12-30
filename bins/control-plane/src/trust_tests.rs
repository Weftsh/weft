use weft_ports::ComputeProvider as _;
use weft_testkit::own_authority::OwnAuthority;
use weft_testkit::traced;

use super::*;
use crate::cloud::Vendors;
use crate::config::{CloudApis, Config};
use crate::loops::Loops;

/// Whoever holds the named authority can read these calls, and the file may have been named for webhooks alone.
#[test]
fn warns_once_that_the_named_authority_is_what_calls_to_vendors_go_by() {
    let vendor = OwnAuthority::start(|_| (200, "{}"));
    let trust = of(Some(&vendor.file()));
    // Two vendors' clients, made of the one trust.
    let (one, other) = (trust.agent(|config| config), trust.agent(|config| config));
    let ((), events) = traced(|| {
        for client in [&one, &other, &one] {
            client.get(&vendor.url).call().unwrap();
        }
    });
    let warned: Vec<_> = events.iter().filter(|event| event.message().contains("SSL_CERT_FILE")).collect();
    let [warning] = warned.as_slice() else { panic!("one warning: {warned:?}") };
    assert_eq!(warning.level, "WARN");
    assert_eq!(warning.fields.get("file"), Some(&vendor.file().display().to_string()));
    assert!(warning.message().contains("can read these calls and change their answers"), "{warning:?}");
}

#[test]
fn an_empty_setting_names_no_file() {
    let of = |value: Option<&str>| named(|key| value.filter(|_| key == "SSL_CERT_FILE").map(str::to_owned));
    assert_eq!((of(None), of(Some(""))), (None, None));
    assert_eq!(of(Some("/etc/weft/ca.pem")), Some(PathBuf::from("/etc/weft/ca.pem")));
}

/// The hook's own `Trust`: the one the vendors' clients share may be held by what panicked.
#[test]
fn a_panic_reaches_a_posthog_that_only_the_named_authority_vouches_for() {
    let posthog = OwnAuthority::start(|_| (200, "{}"));
    crate::errors::report_panics(&posthog.url, "phc_test", Some(posthog.file()));
    std::thread::spawn(|| panic!("made up")).join().unwrap_err();
    assert_eq!(posthog.reached(), ["POST /batch/"]);
}

/// Nobody else vouches for the vendor, so a client made with another `Trust` never reaches it.
#[tokio::test(flavor = "multi_thread")]
async fn the_clouds_and_the_names_in_dns_go_by_the_control_planes_trust() {
    let vendor = OwnAuthority::start(|_| (404, "{}"));
    let api = Some(vendor.url.clone());
    let apis = CloudApis { digitalocean: api.clone(), hetzner: api.clone(), vultr: api };
    for (_, cloud) in Vendors::new(&apis, &of(Some(&vendor.file()))).clouds {
        let _ = cloud.list("a-teams-token", "weft").await;
    }
    let reached = vendor.reached();
    assert_eq!(reached.len(), 3, "each cloud: {reached:?}");

    let mut state = crate::http::tests::state();
    state.vendors.trust = of(Some(&vendor.file()));
    let config = Config::from_env(|key| (key == "WEFT_TOKEN").then(|| "a".repeat(32))).unwrap();
    for publisher in [
        vec!["WEFT_CLOUDFLARE_TOKEN", "WEFT_CLOUDFLARE_API_URL"],
        vec!["WEFT_ROUTE53_ACCESS_KEY_ID", "WEFT_ROUTE53_SECRET_ACCESS_KEY", "WEFT_ROUTE53_API_URL"],
        vec!["WEFT_DIGITALOCEAN_DNS_TOKEN", "WEFT_DIGITALOCEAN_DNS_API_URL"],
    ] {
        let before = vendor.reached().len();
        let env = |key: &str| {
            let to = if key.ends_with("_API_URL") { vendor.url.clone() } else { "made-up".to_owned() };
            publisher.contains(&key).then_some(to)
        };
        let mut loops = Loops::default();
        crate::names_publish::publish_names(&state, &config, env, &mut loops).await.unwrap();
        // The loop asks for the zones as it starts; a client that is refused never arrives, and the test ends on its limit.
        while vendor.reached().len() == before {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }
}
