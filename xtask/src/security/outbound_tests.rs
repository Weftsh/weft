use super::*;

const TEAMS: Named = Named::ByATeam { guard: "if (self.allowed)(address.ip())" };

fn judged(files: &[(&str, &str)], known: &[(&str, Named)]) -> Vec<String> {
    let files = files.iter().map(|(file, text)| ((*file).to_owned(), (*text).to_owned()));
    let (manifests, code): (Vec<_>, Vec<_>) = files.partition(|(file, _)| file.ends_with(MANIFEST));
    judge(&manifests, &code, known)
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

/// `use ureq::{Agent, Body};` and `Agent::config_builder()` say nothing a list of spellings knows, and instant-acme's own
/// client is made inside it.
#[test]
fn refuses_an_adapter_that_depends_on_a_client_however_its_code_spells_it() {
    let code = (
        "crates/adapters/hooks/src/lib.rs",
        "use ureq::{Agent, Body};\nlet agent = Agent::config_builder().build();",
    );
    let unlisted = |manifest: &str| {
        let found = judged(&[("crates/adapters/hooks/Cargo.toml", manifest), code], &[]);
        assert_eq!(
            judged(&[("crates/adapters/hooks/Cargo.toml", manifest)], &[("hooks", Named::ByUs)]),
            [""; 0]
        );
        found
    };
    for (manifest, client) in [
        ("[dependencies]\nureq.workspace = true\n", "ureq"),
        ("[dependencies]\nureq = { version = \"3\", features = [\"json\"] }\n", "ureq"),
        ("[dependencies]\nhttp = { version = \"3\", package = \"ureq\" }\n", "ureq"),
        ("[dependencies]\nhttp = { path = \"../#1\", package = \"ureq\" }\n", "ureq"),
        ("[dependencies]# network\nureq = \"3\"\n", "ureq"),
        ("[dependencies]\nserde.workspace = true\n\n[dependencies.ureq]\nworkspace = true\n", "ureq"),
        ("[target.'cfg(unix)'.dependencies]\nhyper-util = { workspace = true }\n", "hyper-util"),
        ("[dependencies]\ninstant-acme = { workspace = true }\n", "instant-acme"),
        ("[dependencies]\nrussh.workspace = true\n", "russh"),
        ("[dependencies]\nlettre.workspace = true # mail\n", "lettre"),
        ("[dependencies]\nsqlx.workspace = true\n", "sqlx"),
        ("[dependencies]\nweft-reach.workspace = true\n", "weft-reach"),
        ("[dependencies]\ntokio = { workspace = true, features = [\"net\"] }\n", "tokio's net"),
        ("[dependencies]\ntokio = { workspace = true, features = [\n    \"net\", # a\n] }\n", "tokio's net"),
        ("[dependencies.tokio]\nworkspace = true\nfeatures = [\"net\"]\n", "tokio's net"),
    ] {
        let found = unlisted(manifest);
        let said = format!("crates/adapters/hooks/Cargo.toml: `{client}` in an adapter");
        assert!(matches!(found.as_slice(), [one] if one.starts_with(&said)), "{manifest}: {found:?}");
    }
}

#[test]
fn passes_an_adapter_whose_tests_alone_have_a_client() {
    for manifest in [
        "[dependencies]\nserde.workspace = true\n\n[dev-dependencies]\nureq.workspace = true\n",
        "[dev-dependencies.ureq]\nworkspace = true\n[build-dependencies]\nureq.workspace = true\n",
        "[target.'cfg(unix)'.dev-dependencies]\ntokio = { workspace = true, features = [\"net\"] }\n",
        "[package]\ndescription = \"says ureq\"\n[dependencies]\ntokio = { workspace = true, features = [\"time\"] }\n",
        "[dependencies]\nureq-proto.workspace = true # not ureq\n[lints]\nworkspace = true\n",
    ] {
        assert_eq!(judged(&[("crates/adapters/crypto/Cargo.toml", manifest)], &[]), [""; 0], "{manifest}");
    }
}

/// The workspace gives `net` to every crate that has tokio, so no manifest says an adapter uses it.
#[test]
fn refuses_an_adapter_that_opens_a_socket_by_another_name() {
    for text in [
        "use tokio::net::{TcpStream as Stream};\nlet said = Stream::connect(at).await?;",
        "let socket = net::TcpSocket::new_v4()?;",
        "for at in std::net::ToSocketAddrs::to_socket_addrs(&(host, 443))? {",
        "use tokio::net::lookup_host as resolve;",
    ] {
        let found = judged(&[("crates/adapters/hooks/src/lib.rs", text)], &[]);
        assert!(
            matches!(found.as_slice(), [one] if one.contains("who names its hosts")),
            "{text}: {found:?}"
        );
    }
    // What the control plane serves its callers on, and a socket no other machine reaches.
    let serves = ("bins/control-plane/src/serving.rs", "use tokio::net::{TcpListener, TcpStream};");
    let local =
        ("crates/adapters/runc/src/service_client.rs", "let stream = UnixStream::connect(&self.socket)?;");
    assert_eq!(judged(&[serves, local], &[]), [""; 0]);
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
