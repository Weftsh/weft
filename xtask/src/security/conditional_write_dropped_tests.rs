use super::{dropped, methods_of, shape, ships};
use crate::scan::{Strings, at_the_edges};

use std::collections::BTreeSet;

/// As `server_removal::kept` / the #1484 drain step had it: the compare-and-set's bool dropped after `?`.
const SEEN: &str = "store.stand(&record.id, Standing::Draining, Standing::Active, false).await?;";

fn methods(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn found(text: &str) -> Vec<String> {
    dropped("crates/application/src/x.rs", text, &methods(&["stand", "advance", "book_drain"]))
}

#[test]
fn refuses_the_discard_that_left_a_drain_adrift() {
    let problems = found(&format!("async fn kept() {{\n    {SEEN}\n}}\n"));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("stand"), "{problems:?}");
    assert!(problems[0].contains("match on it"), "names the fix: {problems:?}");
    assert!(problems[0].contains("#1484"), "{problems:?}");
}

#[test]
fn refuses_let_underscore_ok_and_drop() {
    for bad in [
        "async fn f() { let _ = self.servers.stand(&id, from, to, false).await?; }",
        "async fn f() { let _moved = self.servers.advance(&id, event, now, None).await?; }",
        "async fn f() { let mut _moved = self.servers.advance(&id, event, now, None).await?; }",
        "async fn f() { self.servers.advance(&id, event, now, None).await.ok(); }",
        "async fn f() { drop(self.moves.book_drain(booking).await); }",
    ] {
        let problems = found(bad);
        assert_eq!(problems.len(), 1, "{bad} -> {problems:?}");
    }
}

#[test]
fn refuses_an_empty_or_comment_only_if_on_the_answer() {
    for bad in [
        "async fn f() {\n    let ok = self.servers.stand(&id, from, to, false).await?;\n    if !ok { /* already Active */ }\n}",
        "async fn f() {\n    let ok = self.servers.stand(&id, from, to, false).await?;\n    if !ok {\n        // already Active\n    }\n}",
        "async fn f() {\n    let ok = self.servers.stand(&id, from, to, false).await?;\n    if ok {}\n}",
        "async fn f() { if !self.servers.stand(&id, from, to, false).await? { /* comment */ } }",
        "async fn f() { if self.servers.stand(&id, from, to, false).await? {} }",
    ] {
        let problems = found(bad);
        assert_eq!(problems.len(), 1, "{bad} -> {problems:?}");
    }
}

#[test]
fn passes_a_match_on_the_answer_as_moving_drain_does() {
    for fine in [
        "async fn f() { if self.servers.stand(&id, from, to, false).await? { next().await?; } }",
        "async fn f() {\n    if self.servers.stand(\n        &id,\n        from,\n        to,\n        false,\n    ).await?\n    {\n        next().await?;\n    }\n}",
        "async fn f() { match self.servers.advance(&id, e, now, None).await? { true => {} false => return Ok(false) } }",
        "async fn f() {\n    let written = self.moves.book_drain(booking).await?;\n    if !written { return Ok(None); }\n}",
        "async fn f() { changed |= self.servers.stand(&id, from, to, false).await?; }",
        "async fn f() { Ok(self.servers.stand(&id, from, to, false).await?) }",
        &format!(
            "async fn f() {{\n    // conditional-write-dropped: already Active when false\n    {SEEN}\n}}"
        ),
        &format!("async fn f() {{ {SEEN} // conditional-write-dropped: already Active when false\n}}"),
        &format!("async fn f() {{\n    // {SEEN}\n}}\n"),
        &format!("const SEEN: &str = r#\"{SEEN}\"#;\n"),
    ] {
        assert_eq!(found(fine), Vec::<String>::new(), "{fine}");
    }
}

#[test]
fn derives_bool_only_methods_from_ports() {
    // The check's shape on this tree: every port is in scope, as `cargo xtask check` runs it.
    let root = crate::own_tree::whole();
    let files = crate::scan::repo_files(root).expect("ls-files");
    let methods = methods_of(root, &files);
    for needed in ["stand", "advance", "book_drain", "book", "book_even", "names_moved", "retire"] {
        assert!(methods.contains(needed), "{needed} missing from {methods:?}");
    }
    // Shared names that also answer Result<(), _> elsewhere must not pollute the set.
    for mixed in ["create", "delete", "remove", "disconnect"] {
        assert!(!methods.contains(mixed), "{mixed} is mixed and should be left out: {methods:?}");
    }
}

#[test]
fn the_application_tree_matches_on_every_conditional_write() {
    // The check's shape on this tree: every application file is in scope, as `cargo xtask check` runs it.
    let root = crate::own_tree::whole();
    let files = crate::scan::repo_files(root).expect("ls-files");
    let code = files
        .iter()
        .filter(|file| ships(file))
        .filter_map(|file| Some((file.clone(), std::fs::read_to_string(root.join(file)).ok()?)))
        .map(|(file, text)| (file, crate::security::without_tests(&text)))
        .collect::<Vec<_>>();
    let problems = shape(root, &files, &code);
    assert_eq!(problems, Vec::<String>::new(), "{problems:?}");
}

#[test]
fn a_quote_a_comment_and_a_string_neither_hide_nor_pass_for_it() {
    at_the_edges(SEEN, Strings::Skipped, |text| !found(text).is_empty());
}
