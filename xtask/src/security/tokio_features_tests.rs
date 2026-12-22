use super::*;

const WORKSPACE: &str = "[workspace.dependencies]\n\
    tokio = { version = \"1\", features = [\"fs\", \"macros\", \"net\", \"rt-multi-thread\", \"signal\"] }\n";

fn missing(text: &str, manifest: &str) -> Vec<String> {
    let asked = [features(WORKSPACE, "workspace.dependencies"), features(manifest, "dependencies")];
    let asked = asked.map(Option::unwrap).concat();
    unasked("crates/adapters/s3/src/limits.rs", text, &asked, "crates/adapters/s3").into_values().collect()
}

/// As the bucket's adapter was: every gate green, and `cargo build -p weft-agent` refused.
#[test]
fn refuses_a_lock_and_a_timer_of_tokios_in_a_crate_that_asks_for_neither() {
    let text = "use tokio::sync::{OwnedSemaphorePermit, Semaphore};\n\nfn a() {\n    \
                tokio::time::timeout(within, taking).await\n}\n";
    let found = missing(text, "[dependencies]\ntokio.workspace = true\n");
    let [sync, time] = found.as_slice() else { panic!("{found:?}") };
    assert!(sync.starts_with("crates/adapters/s3/src/limits.rs:1: tokio's `sync`"), "{sync}");
    assert!(time.starts_with("crates/adapters/s3/src/limits.rs:4: tokio's `time`"), "{time}");
    let asks = "[dependencies]\ntokio = { workspace = true, features = [\n    \"sync\", # its lock\n    \"time\",\n] }\n";
    assert_eq!(missing(text, asks), Vec::<String>::new());
}

#[test]
fn a_feature_only_the_tests_ask_for_is_not_the_programs() {
    let manifest = "[dependencies]\ntokio.workspace = true\n\n[dev-dependencies]\n\
                    tokio = { workspace = true, features = [\"time\"] }\n";
    assert_eq!(missing("tokio::time::sleep(a).await", manifest).len(), 1);
}

#[test]
fn reads_a_list_of_names_and_a_list_within_it() {
    let text = "use tokio::{net::TcpStream, io::{AsyncRead, AsyncWriteExt}, sync::{watch, Mutex}};\n";
    let used: Vec<String> = used(text).into_iter().map(|(_, part)| part).collect();
    assert_eq!(used, ["net", "io::AsyncRead", "io::AsyncWriteExt", "sync"]);
    let found = missing(text, "[dependencies]\ntokio.workspace = true\n");
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn passes_what_every_crate_is_given_and_a_name_that_only_ends_in_tokio() {
    let text = "tokio::spawn(a);\ntokio::select! { }\nuse tokio::io::{AsyncRead, AsyncWrite};\nmy_tokio::sync::a();\n";
    assert_eq!(missing(text, "[dependencies]\ntokio.workspace = true\n"), Vec::<String>::new());
}

#[test]
fn a_crate_whose_tests_alone_have_tokio_is_asked_nothing() {
    let manifest = "[dependencies]\nserde.workspace = true\n\n[dev-dependencies]\ntokio.workspace = true\n";
    assert_eq!(features(manifest, "dependencies"), None);
    assert_eq!(features("[dependencies]\ntokio-rustls.workspace = true\n", "dependencies"), None);
}

/// Cut at its first `#`, the line lost the features after the address, and the crate was refused what it asks for.
#[test]
fn reads_the_features_after_a_mark_in_a_string_and_none_in_a_comment() {
    let asks = "[dependencies]# network\ntokio = { git = \"https://a.test/b#c\", features = [\"time\"] } # \"sync\"\n";
    assert_eq!(features(asks, "dependencies"), Some(vec!["time".to_owned()]));
}
