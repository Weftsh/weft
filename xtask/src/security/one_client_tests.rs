use super::*;
use crate::scan::{Strings, at_the_edges};

const FILE: &str = "crates/adapters/hooks/src/lib.rs";

fn asked(text: &str) -> Vec<String> {
    judge(&[(FILE.to_owned(), text.to_owned())], &[])
}

/// As the first client here was made.
const MADE: &str = "fn new() -> Self {\n    let http = ureq::Agent::config_builder()\n        .build()\n        \
                    .into();\n    Self { http }\n}\n";

#[test]
fn refuses_a_client_and_says_where_it_is_and_what_makes_one() {
    let found = asked(MADE);
    assert!(
        matches!(found.as_slice(), [one] if one.starts_with(&format!("{FILE}:2: `ureq::Agent::config_builder`"))
            && one.contains("make it with `weft_reach::Trust`")),
        "{found:?}"
    );
}

#[test]
fn refuses_every_way_to_a_client() {
    let of_ureq = FUNCTIONS.map(|function| format!("let said = ureq::{function}(url);"));
    let others = [
        "let http = ureq::Agent::new_with_config(config);",
        "let http = ureq::Agent::new_with_defaults();",
        "let http = ureq::Agent::with_parts(config, connector, resolver);",
        "let http = ureq::config::Config::new_agent(&Default::default());",
        "let http = ureq::Agent::from(config);",
        "let http: ureq::Agent = ureq::config::Config::default().into();",
        "let said = request.with_default_agent().run();",
        // On its way to somewhere else, over several lines, and as Rust lets it be written besides.
        "let make = ureq::Agent::config_builder;",
        "let config = given.unwrap_or_else(ureq::config::Config::default);",
        "let http = ::ureq::Agent\n    // Ours.\n    ::new_with_defaults();",
        "let config = <ureq::config::Config as Default>::default();",
        "let http = <::ureq::Agent>::new_with_defaults();",
        "let http = <ureq::Agent as From<ureq::config::Config>>::from(config);",
        "let make = ureq::config::Config::new_agent;",
        "let http = <ureq::config::Config as Settings<u8>>::new_agent(&config);",
        "let had = Had { config, ..ureq::config::Config::default() };",
        "macro_rules! http { () => { ureq::Agent::new_with_defaults() }; }",
        "let said = RequestExt::with_default_agent(request).run();",
    ];
    for way in of_ureq.iter().map(String::as_str).chain(others) {
        assert_eq!(asked(way).len(), 1, "{way}: {:?}", asked(way));
    }
    // The `<` and the `as` of a comparison are no `<T as Trait>`: what follows them is read, and what stands in it.
    for (line, compared) in [
        (
            5,
            "if a < b as u64 {\n    return;\n}\nlet seen: Vec<u8> = Vec::new();\nlet http = ureq::Agent::from(config);",
        ),
        (
            2,
            "let less = a < b as u64;\nlet http = ureq::Agent::new_with_defaults();\nlet seen: Vec<u8> = Vec::new();",
        ),
        (1, "let any = a < b as u64 && ureq::get(url).call().is_ok() && c > d;"),
        (1, "let any = a < b as u64 && ureq::get(url).call().is_ok() && c > ::std::u64::MIN;"),
        (1, "let had = <Had<{ ureq::get }> as Of<u8>>::of();"),
        (1, "let had = <Had as Of<{ ureq::get }>>::of();"),
    ] {
        let found = asked(compared);
        assert!(
            matches!(found.as_slice(), [one] if one.starts_with(&format!("{FILE}:{line}: `ureq::"))),
            "{compared}: {found:?}"
        );
    }
    // A client's own settings, in a file that never says whose they are.
    let of_a_client = asked("let http = self.http.config().new_agent();");
    assert!(
        matches!(of_a_client.as_slice(), [one] if one.starts_with(&format!("{FILE}:1: `.new_agent()`"))),
        "{of_a_client:?}"
    );
    // The settings are made here, and then a client of them.
    for twice in [
        "let http = ureq::config::Config::builder().build().new_agent();",
        "let http = ureq::config::Config::default().new_agent();",
    ] {
        assert_eq!(asked(twice).len(), 2, "{twice}: {:?}", asked(twice));
    }
}

#[test]
fn refuses_a_client_by_whatever_name_it_is_brought_in() {
    for named in [
        "use ureq::{Agent, config::Config};\nlet http = Agent::config_builder().build();",
        "use ureq::{Agent, config::Config};\nlet http: Agent = Config::default().into();",
        "use ureq::{\n    Body,\n    config::{self, ConfigBuilder},\n};\nlet config = config::Config::builder();",
        "use ureq::Agent as Http;\nlet http = Http::new_with_defaults();",
        "use ureq::Agent;\nlet http = Agent::from(config);",
        "use {std::fmt, ::ureq::{Agent as Http, Body,}};\nlet http = Http::new_with_defaults();",
        "use ureq as http;\nlet said = http::get(url).call();",
        "extern crate ureq as http;\nlet said = http::get(url).call();",
        "use ureq::{self as http};\nuse http::config as settings;\nlet config = settings::Config::builder();",
        "let http = Http::new_with_defaults();\ntype Http = ureq::Agent;",
        "use ureq::*;\nlet http = Agent::new_with_defaults();",
        "use ureq::*;\nlet said = get(url).call();",
        "use ureq::config::*;\nlet config = self::Config::builder();",
        // The function alone, which is brought in to be called.
        "use ureq::get;\nlet said = get(url).call();",
        "use ureq::{Error, post as send};\nlet said = send(url).send(body);",
    ] {
        assert_eq!(asked(named).len(), 1, "{named}: {:?}", asked(named));
    }
}

#[test]
fn passes_what_is_not_ureqs_and_what_makes_no_client() {
    for harmless in [
        "let tls = rustls::ClientConfig::builder_with_provider(provider);",
        "use ureq::tls::TlsConfig;\nlet tls = TlsConfig::builder().build();",
        "let image = ImageConfig::default();",
        "use russh::client;\nlet config = Arc::new(client::Config::default());",
        "struct Config;\nlet config = Config::default();\nlet built = Config::builder();",
        "use weft_domain::Agent;\nlet agent = Agent::with_parts(a, b);\nlet other = crate::Agent::config_builder();",
        "let http = trust.agent(|config| config.max_redirects(0));",
        "let said = self.http.get(url).call();\nlet said = (self.http).post(url);",
        "use ureq::*;\nlet said = self.http.get(url).call();\nlet get = headers;\nfn head(of: &str) {}",
        // What a client is named by, and answers.
        "use ureq::{Agent, Body, config::Config};\nfn sent(http: &Agent, config: &Config) -> ureq::Error {}",
        "http: ureq::Agent,",
        "fn lent() -> impl Fn() + use<'static> { ours::get }\n",
        "fn with_default_agent(self) {}",
        "fn new_agent() {}\nlet new_agent = found;\nlet named = new_agent.name;\nlet had = Had { new_agent };",
        "use weft_domain::Agent;\nlet agent = Agent::from(row);\nlet other = weft_domain::Agent::from(row);",
    ] {
        let harmless = format!("use ureq::Body;\n{harmless}");
        assert_eq!(asked(&harmless), [""; 0], "{harmless}");
    }
}

#[test]
fn passes_a_client_of_the_tests() {
    assert_eq!(asked(&format!("#[cfg(test)]\nmod tests {{\n    {}\n}}\n", MADE.trim_end())), [""; 0]);
    // A module that has no `tests` in its name, which a file that names it says only tests build.
    for (by, says) in [
        ("src/lib.rs", "#[cfg(test)]\nmod client;"),
        ("src/main.rs", "#[cfg(test)]\npub(crate) mod client;"),
        ("src/mod.rs", "#[cfg(test)]\nmod client;"),
        ("src.rs", "#[cfg(test)]\nmod client;"),
        ("src/main.rs", "#[cfg(test)]\n#[path = \"client.rs\"]\nmod other;"),
        ("src/server.rs", "#[cfg(test)]\n#[path = \"client.rs\"]\nmod other;"),
        ("src/server.rs", "#[path = \"client.rs\"]\n#[cfg(test)]\nmod other;"),
    ] {
        assert_eq!(beside_a_client(&[(by, says)]), [""; 0], "{by}: {says}");
    }
}

#[test]
fn refuses_a_client_in_a_module_that_only_looks_like_one_of_the_tests() {
    const HERE: &str = "#[cfg(test)]\n#[path = \"client.rs\"]\nmod client;";
    for files in [
        // To Rust these are `src/server/client.rs`, `client.rs` above, and `src/tests/client.rs`.
        &[("src/lib.rs", "pub mod client;\nmod server;"), ("src/server.rs", "#[cfg(test)]\nmod client;")][..],
        &[("src.rs", HERE)],
        &[("src/lib.rs", "#[cfg(test)]\nmod tests {\n    mod client;\n}\npub mod client;")],
        &[("src/lib.rs", "#[cfg(test)]\nmod tests {\n    #[path = \"client.rs\"]\n    mod other;\n}")],
        // Another file, under this one's name.
        &[("src/lib.rs", "#[cfg(test)]\n#[path = \"stand_in.rs\"]\nmod client;")],
        &[("src/lib.rs", "#[path = \"stand_in.rs\"]\n#[cfg(test)]\nmod client;")],
        // One of the two programs that name it ships it.
        &[("src/lib.rs", "pub mod client;"), ("src/main.rs", "#[cfg(test)]\nmod client;")],
        &[("src/lib.rs", "#[cfg(test)]\nmod tests;\nmod client;")],
        &[("other/lib.rs", "#[cfg(test)]\nmod client;")],
    ] {
        let found = beside_a_client(files);
        assert!(
            matches!(found.as_slice(), [one] if one.starts_with("crates/adapters/hooks/src/client.rs:2: ")),
            "{files:?}: {found:?}"
        );
    }
}

/// What is found in `src/client.rs`, which makes a client, and in `files`, each by its path in the same crate.
fn beside_a_client(files: &[(&str, &str)]) -> Vec<String> {
    let all = files.iter().chain(&[("src/client.rs", MADE)]);
    judge(
        &all.map(|(file, text)| (format!("crates/adapters/hooks/{file}"), (*text).to_owned()))
            .collect::<Vec<_>>(),
        &[],
    )
}

#[test]
fn a_listed_file_may_make_one_and_is_taken_off_the_list_once_it_makes_none() {
    let listed: &[Listed] = &[("not moved yet: #1", &[FILE])];
    let judged = |file: &str, text: &str| judge(&[(file.to_owned(), text.to_owned())], listed);
    assert_eq!(judged(FILE, MADE), [""; 0]);
    let moved = "let http = trust.agent(|config| config);";
    let of_its_tests = format!("{moved}\n#[cfg(test)]\nmod tests {{\n    {}\n}}\n", MADE.trim_end());
    for (file, text) in [(FILE, moved), (FILE, of_its_tests.as_str()), ("bins/cli/src/lib.rs", "")] {
        let found = judged(file, text);
        assert!(
            matches!(found.as_slice(), [one] if one.contains(&format!("lists {FILE} (not moved yet: #1)"))),
            "{file}: {found:?}"
        );
    }
}

#[test]
fn is_asked_the_hard_cases() {
    for bad in [
        MADE,
        "use ureq::Agent as Http;\nfn new() -> Http {\n    Http::new_with_defaults()\n}",
        "fn new() {\n    request.with_default_agent();\n}",
        "fn new() {\n    self.http.config().new_agent();\n}",
    ] {
        at_the_edges(bad, Strings::Skipped, |text| !asked(text).is_empty());
    }
}
