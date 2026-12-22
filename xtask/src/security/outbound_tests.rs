use super::*;

const TEAMS: Named = Named::ByATeam { guard: "if (self.allowed)(address.ip())" };

fn judged(files: &[(&str, &str)], known: &[(&str, Named)]) -> Vec<String> {
    let code: Vec<_> = files.iter().map(|(file, text)| ((*file).to_owned(), (*text).to_owned())).collect();
    judge(&code, known)
}

/// The S3 adapter's resolver, as it is.
const GUARDED: &str = "let http = ureq::Agent::with_parts(config, DefaultConnector::new(), Only { allowed });
for address in DefaultResolver::default().resolve(uri, config, timeout)?.iter() {
    if (self.allowed)(address.ip()) && kept.try_push(*address).is_err() {";

#[test]
fn passes_an_adapter_that_judges_each_address_it_resolves_for_a_team() {
    let known = [("s3", TEAMS), ("stripe", Named::ByUs)];
    let files = [
        ("crates/adapters/s3/src/lib.rs", GUARDED),
        ("crates/adapters/stripe/src/api.rs", "let http = ureq::Agent::config_builder()"),
        (
            "bins/control-plane/src/buckets.rs",
            "S3Store::new(&at, key, secret).only_to(weft_domain::is_public)",
        ),
    ];
    assert_eq!(judged(&files, &known), Vec::<String>::new());
}

#[test]
fn refuses_an_adapter_that_does_not_say_who_names_its_hosts() {
    let webhook =
        ("crates/adapters/webhook/src/lib.rs", "let agent: ureq::Agent = ureq::Agent::config_builder()");
    let found = judged(&[webhook], &[]);
    assert!(
        matches!(found.as_slice(), [one] if one.contains("webhook") && one.contains("is_public")),
        "{found:?}"
    );
}

#[test]
fn refuses_a_teams_adapter_whose_guard_is_gone() {
    let unguarded = ("crates/adapters/s3/src/lib.rs", "let http = ureq::Agent::config_builder().build();");
    let found = judged(&[unguarded], &[("s3", TEAMS)]);
    assert!(matches!(found.as_slice(), [one] if one.contains("is gone")), "{found:?}");
}

#[test]
fn refuses_a_program_that_makes_a_client_as_a_test_does() {
    let trusting = "match HttpWebhooks::trusting(vec![address]) {";
    let found = judged(&[("bins/control-plane/src/hooks.rs", trusting)], &[]);
    assert!(matches!(found.as_slice(), [one] if one.contains("::new(")), "{found:?}");
    let new = ("bins/control-plane/src/hooks.rs", "match HttpWebhooks::new() {");
    assert_eq!(judged(&[new], &[]), Vec::<String>::new());
}

/// A rewrite's destination asked with the client that reaches the server's own apps.
#[test]
fn refuses_a_router_that_asks_a_site_a_deploy_names_by_itself() {
    let asks = "let client = Client::builder(TokioExecutor::new()).build(HttpConnector::new());";
    let found = judged(&[("bins/router/src/elsewhere.rs", asks), ("bins/router/src/proxy.rs", asks)], &[]);
    assert!(
        matches!(found.as_slice(), [one] if one.contains("elsewhere.rs") && one.contains("Origins")),
        "{found:?}"
    );
}

#[test]
fn refuses_a_control_plane_that_connects_by_itself_or_leaves_an_adapter_open() {
    let files = [
        ("bins/control-plane/src/hooks.rs", "let said = tokio::net::TcpStream::connect((host, 443)).await?;"),
        // How a server's address was taken before decision 0111.
        ("bins/control-plane/src/state.rs", "shell: SshShell::default(),"),
    ];
    let found = judged(&files, &[]);
    assert!(
        matches!(found.as_slice(), [one, two] if one.contains("hooks.rs") && two.contains("state.rs")),
        "{found:?}"
    );
}
