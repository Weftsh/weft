use super::*;
use crate::scan::{Strings, at_the_edges};

const FILE: &str = "crates/adapters/hooks/src/lib.rs";

fn asked(text: &str) -> Vec<String> {
    judge(FILE, text)
}

/// The client of #2234 as it was before its fix: `Api::at` in `crates/adapters/cloud/src/lib.rs`.
const OF_2234: &str = r#"impl Api {
    fn at(base: &str, vendor: &'static str) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_LIMIT))
            // Its own host alone: a redirect is never followed (decision 0111).
            .max_redirects(0)
            .user_agent("weft-autoscaler")
            .build()
            .into();
        Self { http, base: base.trim_end_matches('/').to_owned(), vendor }
    }
}
"#;

#[test]
fn refuses_the_client_that_failed_and_says_where_it_is_and_what_to_write() {
    let found = asked(OF_2234);
    assert!(
        matches!(found.as_slice(), [one] if one.starts_with(&format!("{FILE}:3: `ureq::Agent::config_builder`"))
            && one.contains("say `.max_idle_connections(0)`") && one.contains("or `.max_idle_age(…)`")),
        "{found:?}"
    );
    for fix in ["max_idle_connections(0)", "max_idle_age(Duration::from_secs(4))"] {
        let fixed = OF_2234.replace(".max_redirects(0)", &format!(".max_redirects(0)\n            .{fix}"));
        assert_eq!(asked(&fixed), [""; 0], "{fix}");
    }
}

#[test]
fn refuses_a_builder_that_does_not_say_for_how_long() {
    for silent in [
        "let config = ureq::config::Config::builder().build();",
        "use ureq::{Agent, config::Config};\nlet http: Agent = Config::builder().build().into();",
        "use ureq::Agent as Http;\nlet http = Http::config_builder().build();",
        "let config = <ureq::Agent>::config_builder().build();",
        "fn config() -> ConfigBuilder<AgentScope> {\n    ureq::Agent::config_builder().max_redirects(0)\n}",
        "let make = ureq::Agent::config_builder;",
        // How many, not for how long.
        "let config = ureq::Agent::config_builder().max_idle_connections(10).build();",
        "let config = ureq::Agent::config_builder().max_idle_connections(0 + most).build();",
        "let config = ureq::Agent::config_builder().max_idle_connections_per_host(0).build();",
        "let config = ureq::Agent::config_builder().max_idle_connections(0).max_idle_connections(10).build();",
        // Said by another client: the next one, one beside it, one it is given.
        "let one = ureq::Agent::config_builder().build();\nlet two = other.max_idle_connections(0).build();",
        "fn one() -> Config {\n    ureq::Agent::config_builder().build()\n}\nfn two() {\n    a.max_idle_age(b);\n}",
        "let (one, two) = (ureq::Agent::config_builder(), other.max_idle_age(short));",
        "let had = Had { one: ureq::Agent::config_builder(), two: other.max_idle_age(short) };",
        "let one = if kept { ureq::Agent::config_builder() } else { other.max_idle_age(short) };",
        "let one = ureq::Agent::config_builder().user_agent(named(other.max_idle_age(short))).build();",
        // Said in a comment or a string, or only read.
        "let one = ureq::Agent::config_builder() // .max_idle_connections(0)\n    .build();",
        "let one = ureq::Agent::config_builder()/* .max_idle_age(short) */.build();",
        "let one = ureq::Agent::config_builder().user_agent(\".max_idle_connections(0)\").build();",
        "let kept = ureq::Agent::config_builder().build().max_idle_age();",
    ] {
        assert_eq!(asked(silent).len(), 1, "{silent}: {:?}", asked(silent));
    }
}

#[test]
fn passes_a_builder_that_says_it() {
    for said in [
        "let config = ureq::Agent::config_builder().max_idle_connections(0).build();",
        "let config = ureq::Agent::config_builder().max_idle_connections(2).max_idle_age(SHORT).build();",
        "use ureq::config::Config;\nlet config = Config::builder()\n    // None.\n    .max_idle_connections( 0 )\n    .build();",
        "fn config() -> ConfigBuilder<AgentScope> {\n    ureq::Agent::config_builder().max_idle_connections(0)\n}",
        "let http = Agent::new(ureq::Agent::config_builder().max_idle_age(SHORT).build());",
        // After a call that is given much, and on what the builder is handed to.
        "let config = ureq::Agent::config_builder().user_agent({ let a = (1, [2]); name(a) }).max_idle_age(SHORT);",
        "let config = <ureq::Agent>::config_builder().tls_config(tls(roots)?).max_idle_age(SHORT);",
        "let config = configured(ureq::Agent::config_builder(), (a, b)).proxy(None).max_idle_connections(0);",
        "let config = configured(ureq::Agent::config_builder())?.max_idle_connections(0).build();",
    ] {
        assert_eq!(asked(said), [""; 0], "{said}");
    }
}

#[test]
fn refuses_each_of_two_clients_on_one_line() {
    let two = "let (a, b) = (ureq::Agent::config_builder().build(), ureq::Agent::config_builder().build());";
    assert_eq!(asked(two).len(), 2, "{:?}", asked(two));
}

#[test]
fn refuses_a_client_that_cannot_say_it() {
    for silent in [
        "let http = ureq::Agent::new_with_defaults();",
        "let http = ureq::agent();",
        "let said = ureq::get(url).call();",
        "let said = ureq::run(request);",
        "use ureq::post;\nlet said = post(url).send(body);",
        "let http = ureq::Agent::new_with_config(ureq::config::Config::default());",
        "use ureq::config::Config;\nlet http: ureq::Agent = Config::default().into();",
        "let said = request.with_default_agent().run();",
    ] {
        let found = asked(silent);
        assert!(
            matches!(found.as_slice(), [one] if one.contains("make it with `ureq::Agent::config_builder()`")),
            "{silent}: {found:?}"
        );
    }
}

#[test]
fn passes_a_client_of_settings_made_elsewhere() {
    for given in [
        "let http = ureq::Agent::new_with_config(config);",
        "let http = ureq::Agent::with_parts(config, connector, resolver);",
        "let http = ureq::Agent::from(config);",
        "let http = config.new_agent();",
        "let http = trust.agent(|config| config.max_redirects(0));",
    ] {
        assert_eq!(asked(given), [""; 0], "{given}");
    }
}

#[test]
fn passes_a_client_of_the_tests() {
    assert_eq!(asked(&format!("#[cfg(test)]\nmod tests {{\n{OF_2234}}}\n")), [""; 0]);
}

#[test]
fn is_asked_the_hard_cases() {
    for bad in [OF_2234.trim_end(), "fn new() {\n    ureq::Agent::new_with_defaults();\n}"] {
        at_the_edges(bad, Strings::Skipped, |text| !asked(text).is_empty());
    }
}
