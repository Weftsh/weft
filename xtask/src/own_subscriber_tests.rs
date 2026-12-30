use super::{set_by_hand, shape};
use crate::scan::{Strings, at_the_edges};
use crate::temp_folder::TempFolder;

/// The problems of `file` when it holds `text`.
fn found_in(file: &str, text: &str) -> Vec<String> {
    let root = TempFolder::new("own-subscriber");
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    shape(&root, &[file.to_owned()])
}

/// Every way there was before #2248, as it stood, and what each is told to call.
#[test]
fn refuses_the_lines_that_set_a_subscriber_by_hand() {
    for (line, instead) in [
        ("    tracing::subscriber::with_default(subscriber(lines.clone()), code);", "heard_by"),
        ("tracing::dispatcher::with_default(&layer, || tracing::warn!(\"again\"));", "heard_by"),
        ("    let here = tracing::subscriber::set_default(subscriber);", "heard_while_kept"),
        ("(move || read(&path), tracing::subscriber::set_default(log))", "heard_while_kept"),
        ("let sent = send(app, &headers, body).with_subscriber(subscriber).await;", "heard_through"),
    ] {
        let found = found_in("bins/router/src/lines_tests.rs", &format!("fn a() {{}}\n{line}\n"));
        let [problem] = found.as_slice() else { panic!("one problem for `{line}`: {found:?}") };
        assert!(problem.starts_with("bins/router/src/lines_tests.rs:2: "), "{problem}");
        assert!(problem.contains(&format!("`weft_testkit::{instead}`")), "{problem}");
    }
}

#[test]
fn refuses_its_other_spellings() {
    for text in [
        "let here = tracing::dispatcher::set_default(&layer);",
        "let here = ::tracing::subscriber::set_default(log);",
        "let here = tracing_core::dispatcher::set_default(&layer);",
        "let here = crate::tracing::subscriber::set_default(log);",
        // Over several lines, with a comment between.
        "tracing::subscriber\n    // Ours.\n    ::with_default(log, code);",
        "let said = work\n    .with_subscriber(\n        log,\n    )\n    .await;",
        // Bound to a name, handed on, with its types, in a macro.
        "let set = tracing::subscriber::set_default;\nlet here = set(log);",
        "let here = Some(log).map(tracing::subscriber::set_default);",
        "tracing::subscriber::with_default::<(), _>(log, code);",
        "work.with_subscriber::<Dispatch>(log).await;",
        "macro_rules! heard { ($code:expr) => { tracing::subscriber::with_default(log(), || $code) }; }",
        // Brought in, by itself, among others, under another name, or with all there is.
        "use tracing::subscriber::with_default;\nwith_default(log, code);",
        "use tracing::{Level, subscriber::{Interest, set_default as set}};\nlet here = set(log);",
        "use tracing::subscriber;\nlet here = subscriber::set_default(log);",
        "use tracing::dispatcher as to;\nto::with_default(&layer, code);",
        "use tracing::subscriber::{self as own, Interest};\nown::with_default(log, code);",
        "use tracing as t;\nt::subscriber::with_default(log, code);",
        "let here = own::set_default(log);\nuse tracing::subscriber as own;",
        "use tracing::subscriber::*;\nwith_default(log, code);",
        // By their traits.
        "let here = tracing_subscriber::fmt().finish().set_default();",
        "let here = registry()\n    .with(layer)\n    .set_default();",
        "let here = SubscriberInitExt::set_default(log);",
        "use tracing_subscriber::util::SubscriberInitExt as Init;\nlet here = Init::set_default(log);",
        "let here = <Log as tracing_subscriber::util::SubscriberInitExt>::set_default(log);",
        "WithSubscriber::with_subscriber(work, log).await;",
        "<Work as WithSubscriber>::with_subscriber(work, log).await;",
    ] {
        let found = found_in("crates/adapters/ssh/src/lib.rs", text);
        assert_eq!(found.len(), 1, "`{text}`: {found:?}");
    }
}

#[test]
fn takes_what_only_looks_like_it() {
    for text in [
        "tracing::subscriber::set_global_default(log).unwrap();",
        "crate::loops::aside(work.with_current_subscriber());",
        "use tracing::instrument::WithSubscriber;\nlet work = work.with_current_subscriber();",
        "Targets::new().with_default(Level::WARN).with_target(\"weft\", Level::INFO)",
        "Targets::with_default(Targets::new(), Level::WARN)",
        "weft_testkit::heard_by(log, code);\n// and not tracing::subscriber::with_default(log, code)",
        "let why = \"tracing::subscriber::with_default(log, code)\";",
        "let kept: tracing::subscriber::DefaultGuard = weft_testkit::heard_while_kept(log);",
        // Names of our own.
        "fn with_default(level: Level) {}\nfn all() { with_default(Level::WARN) }",
        "fn with_subscriber(log: Log) {}\nfn all() { with_subscriber(log) }",
        "use crate::settings::with_default;\nlet all = with_default(1);",
        "let all = crate::subscriber::with_default(1);",
        "let all = Settings { size: 1, ..Settings::with_default() };",
        "settings.set_default(\"size\", 1);",
        "let has = self.with_subscriber;",
        "let team = <Settings as Kept>::set_default(settings);",
    ] {
        let found = found_in("bins/agent/src/lines.rs", text);
        assert!(found.is_empty(), "`{text}`: {found:?}");
    }
}

#[test]
fn reads_the_rust_of_bins_and_crates_but_for_the_steps_and_the_testkit() {
    let sets = "tracing::subscriber::with_default(log, code);";
    for file in ["bins/agent/tests/lines.rs", "crates/features/src/part.rs", "crates/testkit_more/src/lib.rs"]
    {
        assert_eq!(found_in(file, sets).len(), 1, "{file}");
    }
    for file in
        ["crates/features/src/steps/weft_logs.rs", "crates/testkit/src/traced.rs", "bins/agent/lines.md"]
    {
        assert!(found_in(file, sets).is_empty(), "{file}");
    }
}

#[test]
fn is_asked_the_hard_cases() {
    for bad in [
        "fn a() {\n    tracing::subscriber::with_default(log, code);\n}",
        "use tracing::dispatcher::{self as to};\nfn a() {\n    let here = to::set_default(&layer);\n}",
        "use tracing::subscriber::*;\nfn a() {\n    let here = set_default(log);\n}",
        "fn a() {\n    work.with_subscriber(log);\n}",
        "fn a() {\n    let here = log.set_default();\n}",
    ] {
        at_the_edges(bad, Strings::Skipped, |text| !set_by_hand(text).is_empty());
    }
}
