use serde_json::json;

use super::*;

fn passed(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

#[test]
fn reaches_a_proxy_on_the_servers_loopback_by_its_port() {
    assert_eq!(on_loopback("http://127.0.0.1:3128/"), Some(3128));
    assert_eq!(on_loopback("http://user:secret@127.0.0.1:35517"), Some(35517));
    assert_eq!(on_loopback("http://localhost:8888"), Some(8888));
    assert_eq!(on_loopback("http://[::1]:3128"), Some(3128));
    assert_eq!(on_loopback("127.0.0.2:3128"), Some(3128), "no scheme: a host and port");
    assert_eq!(on_loopback("http://127.0.0.1"), Some(80), "the scheme's own port");
    assert_eq!(on_loopback("https://localhost/"), Some(443));
    assert_eq!(
        on_loopback("http://proxy.internal:3128"),
        None,
        "a proxy elsewhere is reached as anything else is"
    );
    assert_eq!(on_loopback("http://10.0.0.1:3128"), None);
    assert_eq!(on_loopback("http://127.0.0.1:notaport"), None);
    assert_eq!(on_loopback(""), None);
}

#[test]
fn forwards_out_only_the_proxies_and_what_it_is_handed_never_an_apps_port() {
    let settings = passed(&[
        ("HTTPS_PROXY", "http://127.0.0.1:35517"),
        ("https_proxy", "http://127.0.0.1:35517"),
        ("HTTP_PROXY", "http://127.0.0.1:20001"),
        ("NO_PROXY", "localhost:9999"),
        ("SSL_CERT_FILE", "/etc/ssl/127.0.0.1:443"),
        ("http_proxy", "http://proxy.example:8080"),
    ]);
    assert_eq!(outward(&settings, &[8080, 0]), vec![8080, 35517]);
    assert_eq!(outward(&[], &[]), Vec::<u16>::new());
}

#[test]
fn says_what_pasta_forwards() {
    let none = Forwards::default();
    assert_eq!((none.inward(), none.outward()), ("none".to_owned(), "none".to_owned()));
    let both = Forwards { inward: Some((21000, 80)), outward: vec![3128, 8080] };
    assert_eq!((both.inward(), both.outward()), ("127.0.0.1/21000:80".to_owned(), "3128,8080".to_owned()));
}

#[test]
fn resolves_through_pasta_with_the_servers_search_domains() {
    let server = "# made by systemd-resolved\nnameserver 127.0.0.53\noptions edns0 trust-ad\nsearch example.internal\n";
    assert_eq!(resolver(server), "nameserver 169.254.1.1\noptions edns0 trust-ad\nsearch example.internal\n");
    assert_eq!(resolver(""), "nameserver 169.254.1.1\n");
}

#[test]
fn joins_the_network_alone_or_with_pastas_user_namespace() {
    let linux = json!({
        "namespaces": [{"type": "pid"}, {"type": "network"}, {"type": "user"}],
        "uidMappings": [{"containerID": 0, "hostID": 1000, "size": 1}],
        "gidMappings": [{"containerID": 0, "hostID": 1000, "size": 1}],
    });
    let joined = Joined { holder: 42, user: false, resolver: PathBuf::from("/b/resolv.conf") };
    let mut alone = linux.as_object().unwrap().clone();
    join(&mut alone, &joined);
    assert_eq!(
        alone["namespaces"],
        json!([{"type": "pid"}, {"type": "user"}, {"type": "network", "path": "/proc/42/ns/net"}])
    );
    assert!(alone.contains_key("uidMappings"), "its own user namespace, mapped as it was");

    let mut with_user = linux.as_object().unwrap().clone();
    join(&mut with_user, &Joined { user: true, ..joined });
    assert_eq!(
        with_user["namespaces"],
        json!([
            {"type": "pid"},
            {"type": "user", "path": "/proc/42/ns/user"},
            {"type": "network", "path": "/proc/42/ns/net"}
        ])
    );
    assert!(!with_user.contains_key("uidMappings") && !with_user.contains_key("gidMappings"));
}
