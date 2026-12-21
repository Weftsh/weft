//! The settings for where Weft's names are published, read from the environment as the control plane reads it.

use super::*;

fn settings(vars: &[(&str, &str)]) -> Result<Option<Settings>, String> {
    let get = |key: &str| vars.iter().find(|(k, _)| *k == key).map(|(_, v)| (*v).to_owned());
    Settings::from_env(get, "https://api.weft.sh:8443/v1")
}

#[test]
fn publishes_names_nowhere_unless_told_where() {
    assert_eq!(settings(&[]), Ok(None));
    assert_eq!(settings(&[("WEFT_DNS_LISTEN", " "), ("WEFT_CLOUDFLARE_TOKEN", "")]), Ok(None));
}

#[test]
fn names_its_own_host_as_the_name_server_unless_told_others() {
    let own = settings(&[("WEFT_DNS_LISTEN", "0.0.0.0:53")]).unwrap().unwrap();
    let answer =
        Publisher::Answer { listen: "0.0.0.0:53".parse().unwrap(), nameservers: vec!["api.weft.sh".into()] };
    assert_eq!(own, Settings { publisher: answer, private: false });
    assert_eq!(own.settle(), Duration::ZERO, "a name server of its own is no API to spare");
    let named = settings(&[
        ("WEFT_DNS_LISTEN", "[::]:53"),
        ("WEFT_DNS_NAMESERVERS", "ns1.weft.sh, ns2.weft.sh,"),
        ("WEFT_DNS_PRIVATE_ADDRESSES", "1"),
    ])
    .unwrap()
    .unwrap();
    let Publisher::Answer { nameservers, .. } = &named.publisher else { panic!("{named:?}") };
    assert_eq!(nameservers, &["ns1.weft.sh", "ns2.weft.sh"]);
    assert!(named.private);
}

#[test]
fn publishes_in_cloudflare_given_a_token_and_never_shows_it() {
    let cloudflare = settings(&[("WEFT_CLOUDFLARE_TOKEN", " cf-secret-token ")]).unwrap().unwrap();
    let api = weft_adapter_cloudflare::API.to_owned();
    assert_eq!(cloudflare.publisher, Publisher::Cloudflare { token: "cf-secret-token".into(), api });
    assert_eq!(cloudflare.settle(), CLOUDFLARE_SETTLE);
    assert!(!format!("{cloudflare:?}").contains("cf-secret-token"), "{cloudflare:?}");
    let stand_in = settings(&[
        ("WEFT_CLOUDFLARE_TOKEN", "t"),
        ("WEFT_CLOUDFLARE_API_URL", "http://127.0.0.1:4704/client/v4"),
    ]);
    let Publisher::Cloudflare { api, .. } = stand_in.unwrap().unwrap().publisher else {
        panic!("Cloudflare")
    };
    assert_eq!(api, "http://127.0.0.1:4704/client/v4");
}

#[test]
fn says_what_is_wrong_with_a_setting() {
    assert!(settings(&[("WEFT_DNS_LISTEN", "53")]).unwrap_err().contains("0.0.0.0:53"));
    let switch = settings(&[("WEFT_DNS_LISTEN", "0.0.0.0:53"), ("WEFT_DNS_PRIVATE_ADDRESSES", "yes")]);
    assert!(switch.unwrap_err().contains("1 or 0"));
    let both = settings(&[("WEFT_DNS_LISTEN", "0.0.0.0:53"), ("WEFT_CLOUDFLARE_TOKEN", "t")]);
    assert_eq!(
        both.unwrap_err(),
        "WEFT_DNS_LISTEN and WEFT_CLOUDFLARE_TOKEN are both set: Weft's names are published in one place, so keep one"
    );
    let three = settings(&[
        ("WEFT_DNS_LISTEN", "0.0.0.0:53"),
        ("WEFT_CLOUDFLARE_TOKEN", "t"),
        ("WEFT_ROUTE53_ACCESS_KEY_ID", "AKID"),
        ("WEFT_ROUTE53_SECRET_ACCESS_KEY", "secret"),
    ]);
    let three = three.unwrap_err();
    assert!(
        three
            .starts_with("WEFT_DNS_LISTEN, WEFT_CLOUDFLARE_TOKEN and WEFT_ROUTE53_ACCESS_KEY_ID are all set")
    );
    assert!(!three.contains("secret"), "{three}");
    let api = settings(&[("WEFT_CLOUDFLARE_TOKEN", "t"), ("WEFT_CLOUDFLARE_API_URL", "api.cloudflare.com")]);
    assert!(api.unwrap_err().contains("is a URL"));
}

#[test]
fn finds_the_host_of_a_url() {
    assert_eq!(host("https://api.weft.sh:8443/v1").as_deref(), Some("api.weft.sh"));
    assert_eq!(host("http://user@[::1]:4700").as_deref(), Some("::1"));
    assert_eq!(host("http://"), None);
}

#[test]
fn publishes_in_route_53_given_a_key_and_never_shows_its_secret() {
    let keyed = settings(&[
        ("WEFT_ROUTE53_ACCESS_KEY_ID", "AKIDWEFT"),
        ("WEFT_ROUTE53_SECRET_ACCESS_KEY", "r53-secret-key"),
        ("WEFT_ROUTE53_SESSION_TOKEN", "r53-session-token"),
    ])
    .unwrap()
    .unwrap();
    let credentials = Credentials {
        access_key_id: "AKIDWEFT".into(),
        secret_access_key: "r53-secret-key".into(),
        session_token: Some("r53-session-token".into()),
    };
    assert_eq!(
        keyed.publisher,
        Publisher::Route53 { credentials, api: weft_adapter_route53::API.to_owned() }
    );
    assert_eq!(keyed.settle(), ROUTE53_SETTLE);
    let shown = format!("{keyed:?}");
    assert!(
        shown.contains("AKIDWEFT") && !shown.contains("r53-secret-key") && !shown.contains("r53-session"),
        "{shown}"
    );
    let stand_in = settings(&[
        ("WEFT_ROUTE53_ACCESS_KEY_ID", "a"),
        ("WEFT_ROUTE53_SECRET_ACCESS_KEY", "s"),
        ("WEFT_ROUTE53_API_URL", "http://127.0.0.1:4705/"),
    ]);
    let Publisher::Route53 { api, .. } = stand_in.unwrap().unwrap().publisher else { panic!("Route 53") };
    assert_eq!(api, "http://127.0.0.1:4705");
}

#[test]
fn says_what_is_wrong_with_a_route_53_setting() {
    let half = settings(&[("WEFT_ROUTE53_ACCESS_KEY_ID", "a")]);
    assert!(half.unwrap_err().contains("go together"));
    let with_path = settings(&[
        ("WEFT_ROUTE53_ACCESS_KEY_ID", "a"),
        ("WEFT_ROUTE53_SECRET_ACCESS_KEY", "s"),
        ("WEFT_ROUTE53_API_URL", "https://proxy.example/route53"),
    ]);
    assert!(with_path.unwrap_err().contains("a scheme and a host"));
    let three = settings(&[
        ("WEFT_DNS_LISTEN", "0.0.0.0:53"),
        ("WEFT_CLOUDFLARE_TOKEN", "t"),
        ("WEFT_ROUTE53_SECRET_ACCESS_KEY", "s"),
    ]);
    let three = three.unwrap_err();
    assert!(
        three
            .starts_with("WEFT_DNS_LISTEN, WEFT_CLOUDFLARE_TOKEN and WEFT_ROUTE53_ACCESS_KEY_ID are all set"),
        "{three}"
    );
}

#[test]
fn publishes_in_digitalocean_given_a_token_and_never_shows_it() {
    let digitalocean = settings(&[("WEFT_DIGITALOCEAN_DNS_TOKEN", " do-secret-token ")]).unwrap().unwrap();
    let api = weft_adapter_digitalocean_dns::API.to_owned();
    assert_eq!(digitalocean.publisher, Publisher::DigitalOcean { token: "do-secret-token".into(), api });
    assert_eq!(digitalocean.settle(), DIGITALOCEAN_SETTLE);
    assert!(!format!("{digitalocean:?}").contains("do-secret-token"), "{digitalocean:?}");
    let stand_in = settings(&[
        ("WEFT_DIGITALOCEAN_DNS_TOKEN", "t"),
        ("WEFT_DIGITALOCEAN_DNS_API_URL", "http://127.0.0.1:4706/v2"),
    ]);
    let Publisher::DigitalOcean { api, .. } = stand_in.unwrap().unwrap().publisher else {
        panic!("DigitalOcean")
    };
    assert_eq!(api, "http://127.0.0.1:4706/v2");
}

#[test]
fn refuses_digitalocean_beside_another_publisher() {
    let both = settings(&[("WEFT_CLOUDFLARE_TOKEN", "t"), ("WEFT_DIGITALOCEAN_DNS_TOKEN", "d")]);
    assert_eq!(
        both.unwrap_err(),
        "WEFT_CLOUDFLARE_TOKEN and WEFT_DIGITALOCEAN_DNS_TOKEN are both set: Weft's names are published in one place, so keep one"
    );
    let four = settings(&[
        ("WEFT_DNS_LISTEN", "0.0.0.0:53"),
        ("WEFT_CLOUDFLARE_TOKEN", "t"),
        ("WEFT_ROUTE53_ACCESS_KEY_ID", "AKID"),
        ("WEFT_ROUTE53_SECRET_ACCESS_KEY", "secret"),
        ("WEFT_DIGITALOCEAN_DNS_TOKEN", "d"),
    ]);
    let four = four.unwrap_err();
    assert!(
        four.starts_with(
            "WEFT_DNS_LISTEN, WEFT_CLOUDFLARE_TOKEN, WEFT_ROUTE53_ACCESS_KEY_ID and WEFT_DIGITALOCEAN_DNS_TOKEN are all set"
        ),
        "{four}"
    );
    assert!(!four.contains("secret"), "{four}");
    let api = settings(&[
        ("WEFT_DIGITALOCEAN_DNS_TOKEN", "t"),
        ("WEFT_DIGITALOCEAN_DNS_API_URL", "api.digitalocean.com"),
    ]);
    assert!(api.unwrap_err().contains("is a URL"));
}
