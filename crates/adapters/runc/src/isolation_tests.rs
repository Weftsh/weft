use serde_json::json;

use super::*;

fn passed(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

#[test]
fn never_sends_a_call_to_a_proxy() {
    let proxied = passed(&[
        ("HTTPS_PROXY", "http://127.0.0.1:3128"),
        ("NO_PROXY", "localhost,.example.com"),
        ("LANG", "C"),
    ]);
    assert_eq!(
        not_proxying_calls(&proxied),
        passed(&[
            ("HTTPS_PROXY", "http://127.0.0.1:3128"),
            ("NO_PROXY", "localhost,.example.com,.internal"),
            ("LANG", "C"),
            ("no_proxy", ".internal"),
        ])
    );
    let kept = passed(&[("http_proxy", "http://p:8080"), ("no_proxy", ".internal"), ("NO_PROXY", "")]);
    assert_eq!(
        not_proxying_calls(&kept),
        passed(&[("http_proxy", "http://p:8080"), ("no_proxy", ".internal"), ("NO_PROXY", ".internal")])
    );
    assert_eq!(
        not_proxying_calls(&passed(&[("LANG", "C")])),
        passed(&[("LANG", "C")]),
        "no proxy, nothing to say"
    );
}

#[test]
fn says_what_pasta_forwards() {
    let none = Forwards::default();
    assert_eq!((none.inward(), none.outward()), ("none".to_owned(), "none".to_owned()));
    let both = Forwards { inward: Some((21000, 80)), outward: vec![3128, 8080], ..Forwards::default() };
    assert_eq!((both.inward(), both.outward()), ("127.0.0.1/21000:80".to_owned(), "3128,8080".to_owned()));
    let calling = Forwards { caller: Some(21901), ..both };
    assert_eq!(calling.outward(), "3128,8080,80:21901", "its own port 80 is its caller port on the server's");
    assert_eq!(Forwards { caller: Some(21901), ..Forwards::default() }.outward(), "80:21901");
    let linked = Forwards { services: vec![to(5432, 21902), to(6379, 21903)], ..calling };
    assert_eq!(linked.outward(), "3128,8080,80:21901,5432:21902,6379:21903");
}

fn to(inside: u16, on_server: u16) -> ServicePort {
    ServicePort { inside, on_server }
}

/// pasta ends where a port is named twice, and the app would not start.
#[test]
fn gives_no_port_twice_and_says_which_service_the_app_starts_without() {
    use weft_domain::ImageConfig;
    use weft_ports::{ImageProcess, ProcessCalls};
    let app = crate::runtime::tests::spec("prj_1.rev_1.web", "", Path::new("/b"));
    assert_eq!(services(&app, &[]), (Vec::new(), Vec::new()), "linked to nothing, nothing to say");
    let linked = vec![to(5432, 21902), to(5432, 21903), to(80, 21904), to(3128, 21905), to(6379, 21906)];
    let calls = ProcessCalls { port: 21901, hosts: PathBuf::from("/h"), services: linked };
    let app = weft_ports::ProcessSpec { calls: Some(calls), ..app };
    let without = |inside: u16, on_server: u16, why: &str| {
        format!(
            "weft: started without a way to its service on port {inside} (port {on_server} on the server): {why}\n"
        )
    };
    let (given, said) = services(&app, &[3128]);
    assert_eq!(given, [to(5432, 21902), to(6379, 21906)]);
    assert_eq!(
        said,
        [
            without(
                5432,
                21903,
                "another of its services has that port, and the names of both lead to that one"
            ),
            without(80, 21904, "that port leads elsewhere already, and the service's name leads there too"),
            without(3128, 21905, "that port leads elsewhere already, and the service's name leads there too"),
        ]
    );
    let config = ImageConfig { exposed_ports: vec![5432], ..ImageConfig::default() };
    let image = ImageProcess { rootfs: PathBuf::from("/b/rootfs"), config, port: 20001 };
    let (given, said) = services(&weft_ports::ProcessSpec { image: Some(image), ..app }, &[]);
    assert_eq!(given, [to(3128, 21905), to(6379, 21906)], "both on 5432 give way to the image's own");
    let itself = "it listens on that port itself, and the service's name leads to the app itself";
    assert_eq!(said[..2], [21902, 21903].map(|port| without(5432, port, itself)));
}

#[test]
fn forwards_an_apps_calls_unless_its_image_listens_where_they_go() {
    use weft_domain::ImageConfig;
    use weft_ports::{ImageProcess, ProcessCalls};
    let calls =
        ProcessCalls { port: 21901, hosts: PathBuf::from("/var/lib/weft/calls-hosts"), services: Vec::new() };
    let app = crate::runtime::tests::spec("prj_1.rev_1.web", "", Path::new("/b"));
    assert_eq!(caller(&app), None, "no calls, nothing forwarded");
    let calling = weft_ports::ProcessSpec { calls: Some(calls), ..app };
    assert_eq!(caller(&calling), Some(21901));
    let image = |port: u16| ImageProcess {
        rootfs: PathBuf::from("/b/rootfs"),
        config: ImageConfig { exposed_ports: vec![port], ..ImageConfig::default() },
        port: 20001,
    };
    let on_3000 = weft_ports::ProcessSpec { image: Some(image(3000)), ..calling.clone() };
    assert_eq!((caller(&on_3000), calls_out(&on_3000)), (Some(21901), true));
    assert_eq!(calls_nobody(&on_3000), None, "it calls them, and nothing is said");
    let on_80 = weft_ports::ProcessSpec { image: Some(image(80)), ..calling };
    assert_eq!(caller(&on_80), None, "nginx on 80 keeps it: pasta cannot listen there too");
    assert!(!calls_out(&on_80), "with no service either, every name would reach nginx itself");
    let none = "weft: its image listens on port 80, where calls to the team's other apps go: it calls none of them by name";
    assert_eq!(calls_nobody(&on_80), Some(format!("{none}\n")), "it is shown no names");
    let mut linked = on_80;
    linked.calls.as_mut().unwrap().services = vec![to(5432, 21902)];
    assert!(calls_out(&linked), "it finds its service by name");
    let itself = format!("{none}, and `<project>.internal` leads to the app itself\n");
    assert_eq!(calls_nobody(&linked), Some(itself), "the file that names its service names them too");
}

#[test]
fn joins_the_network_alone_with_pastas_user_namespace_or_by_being_started_in_both() {
    let linux = json!({
        "namespaces": [{"type": "pid"}, {"type": "network"}, {"type": "user"}],
        "uidMappings": [{"containerID": 0, "hostID": 1000, "size": 1}],
        "gidMappings": [{"containerID": 0, "hostID": 1000, "size": 1}],
    });
    let joined = Joined { holder: 42, joins: Joins::Network, resolver: PathBuf::from("/b/resolv.conf") };
    let mut alone = linux.as_object().unwrap().clone();
    join(&mut alone, &joined);
    assert_eq!(
        alone["namespaces"],
        json!([{"type": "pid"}, {"type": "user"}, {"type": "network", "path": "/proc/42/ns/net"}])
    );
    assert!(alone.contains_key("uidMappings"), "its own user namespace, mapped as it was");

    let mut with_user = linux.as_object().unwrap().clone();
    join(&mut with_user, &Joined { joins: Joins::WithUser, ..joined.clone() });
    assert_eq!(
        with_user["namespaces"],
        json!([
            {"type": "pid"},
            {"type": "user", "path": "/proc/42/ns/user"},
            {"type": "network", "path": "/proc/42/ns/net"}
        ])
    );
    assert!(!with_user.contains_key("uidMappings") && !with_user.contains_key("gidMappings"));
    assert_eq!(entering(Some(&joined)), Vec::<String>::new());

    // runsc for an agent that is not root, started inside both: it names neither, and so shares them.
    let inside = Joined { joins: Joins::StartedInside, ..joined };
    let mut started_inside = linux.as_object().unwrap().clone();
    join(&mut started_inside, &inside);
    assert_eq!(started_inside["namespaces"], json!([{"type": "pid"}]));
    assert!(!started_inside.contains_key("uidMappings") && !started_inside.contains_key("gidMappings"));
    assert_eq!(
        entering(Some(&inside)),
        ["nsenter", "--target", "42", "--user", "--net", "--preserve-credentials", "--"]
    );
    assert_eq!(entering(None), Vec::<String>::new());
}
