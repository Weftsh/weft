use super::{methods_of, shape};
use crate::scan::{Strings, at_the_edges};
use crate::temp_folder::TempFolder;

/// As `server_removal::kept` / the #1484 drain step had it: the compare-and-set's bool dropped after `?`.
const SEEN: &str = "store.stand(&record.id, Standing::Draining, Standing::Active, false).await?;";

const PORT: &str = "trait Servers {
    fn stand(&self, id: &Id) -> impl Future<Output = Result<bool, E>> + Send;
    fn advance(&self, id: &Id) -> impl Future<Output = Result<bool, E>> + Send;
}
";

/// What the check says of `text` as a file of the application, given what `cargo xtask check` gives it: the text without
/// its comment lines, and the file on disk.
fn found(text: &str) -> Vec<String> {
    let root = TempFolder::new("write-dropped");
    let files = ["crates/ports/src/servers.rs", "crates/application/src/x.rs"];
    for (file, text) in files.iter().zip([PORT, text]) {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let files = files.map(str::to_owned);
    shape(&root, &files, &crate::security::code(&root, &files))
}

fn found_in_a_function(body: &str) -> Vec<String> {
    found(&format!("async fn f() {{\n    {body}\n}}\n"))
}

#[test]
fn refuses_the_discard_that_left_a_drain_adrift() {
    let problems = found_in_a_function(SEEN);
    assert_eq!(problems.len(), 1, "{problems:?}");
    let said = "crates/application/src/x.rs:2: `stand` drops the bool answer";
    assert!(problems[0].starts_with(said), "{problems:?}");
    assert!(problems[0].contains("match on it"), "names the fix: {problems:?}");
    assert!(problems[0].contains("// conditional-write-dropped: <reason>"), "and the other: {problems:?}");
}

#[test]
fn refuses_every_way_to_throw_the_answer_away() {
    for bad in [
        "let _ = self.servers.stand(&id).await?;",
        "let _: bool = self.servers.stand(&id).await?;",
        "let _: Result<bool, E> = self.servers.stand(&id).await;",
        "let _moved = self.servers.advance(&id).await?;",
        "let mut _moved = self.servers.advance(&id).await?;",
        "_ = self.servers.stand(&id).await?;",
        "self.servers.advance(&id).await.ok();",
        "drop(self.servers.stand(&id).await);",
        "drop(self.servers.stand(&id).await?);",
        "self.servers.stand(&id).await.map_err(Into::into)?;",
        "self.servers\n        .stand(&id)\n        .await\n        .map_err(|error| E::from(error))?;",
        "self.servers.stand(&id).await.unwrap_or(false);",
        "self.servers.stand(&id).await.unwrap_or_default();",
        "ServerStore::stand(&self.servers, &id).await?;",
        "each(&id, |x| x && y).servers.stand(&id).await?;",
        // As `edge.rs` hid that `forget_edge` was refused.
        "match gone {\n        Ok(()) | Err(NotFound(_)) => {\n            self.servers.stand(&id).await.map(|_| ()).map_err(E::from)\n        }\n        Err(error) => Err(error),\n    }",
        "self.servers.stand(&id).await.map(drop)?;",
        "self.servers.stand(&id).await.map(|_moved| ())",
        "if self.servers.stand(&id).await.is_ok() { next(); }",
        "if let Err(error) = self.servers.stand(&id).await { warn(error); }",
        "if let Ok(_) = self.servers.stand(&id).await { next(); }",
        "let Ok(_) = self.servers.stand(&id).await else { return };",
        "match self.servers.stand(&id).await { Ok(_) => next(), Err(error) => warn(error) }",
        // Read, and nothing done about it.
        "if self.servers.stand(&id).await? {}",
        "if !self.servers.stand(&id).await? { /* It moved on. */ }",
        "let ok = self.servers.stand(&id).await?;\n    if !ok { /* It moved on. */ }",
        "let moved = self.servers.stand(&id).await?;\n    if !moved {\n        // It moved on.\n    }\n    next();",
    ] {
        let problems = found_in_a_function(bad);
        assert_eq!(problems.len(), 1, "{bad} -> {problems:?}");
    }
}

#[test]
fn passes_a_match_on_the_answer_as_moving_drain_does() {
    for fine in [
        "if self.servers.stand(&id).await? { next().await?; }",
        "if self.servers.stand(\n        &id,\n    ).await?\n    {\n        next().await?;\n    }",
        "if a && !self.servers.stand(&id).await? { return Ok(false); }",
        "if !self.servers.stand(&id).await? {} else { next(); }",
        "match self.servers.advance(&id).await? { true => {} false => return Ok(false) }",
        "match self.servers.advance(&id).await { Ok(true) => next(), Ok(_) => {} Err(error) => warn(error) }",
        "if let Ok(true) = self.servers.advance(&id).await { next(); }",
        "let Ok(moved) = self.servers.advance(&id).await else { return };",
        "let written = self.servers.advance(&id).await?;\n    if !written {\n        return Ok(false);\n    }",
        "let mut written = self.servers.advance(&id).await.map_err(E::from)?;",
        "changed |= self.servers.stand(&id).await?;",
        "Ok(self.servers.stand(&id).await?)",
        "return self.servers.stand(&id).await.map_err(E::from);",
        "self.servers.stand(&id).await.map_err(E::from)",
        "self.servers.stand(&id).await?.then(|| next());",
        "match a { A => self.servers.stand(&id).await?, B => false }",
        // The use case's own of that name, which answers what it likes.
        "if let Err(error) = self.stand(&id).await { warn(error); }",
        "self.stand(&id).await?;",
        &format!("// {SEEN}"),
        &format!("say(r#\"{SEEN}\"#);"),
    ] {
        assert_eq!(found_in_a_function(fine), Vec::<String>::new(), "{fine}");
    }
}

#[test]
fn takes_a_marker_with_a_reason_on_the_statement_or_right_above_it() {
    let why = "// conditional-write-dropped: already Active when refused";
    let long = "store\n        .stand(&id)\n        .await\n        .map_err(E::from)?;";
    for fine in [
        format!("{why}\n    {SEEN}"),
        format!("{why},\n    // as another undrain leaves it.\n    {SEEN}"),
        format!("// Put back.\n    {why}\n    {SEEN}"),
        format!("{SEEN} {why}"),
        format!("{why}\n    {long}"),
        format!("{long} {why}"),
    ] {
        assert_eq!(found_in_a_function(&fine), Vec::<String>::new(), "{fine}");
    }
    for bad in [
        format!("// conditional-write-dropped:\n    {SEEN}"),
        format!("{why}\n\n    {SEEN}"),
        format!("{why}\n    next();\n    {SEEN}"),
        format!("{SEEN}\n    {why}"),
        format!("say(\"{why}\"); {SEEN}"),
    ] {
        assert_eq!(found_in_a_function(&bad).len(), 1, "{bad}");
    }
}

#[test]
fn derives_bool_only_methods_from_ports() {
    let root = crate::own_tree::whole();
    let files = crate::scan::repo_files(root).expect("ls-files");
    let methods = methods_of(root, &files);
    for needed in
        ["stand", "advance", "forget_edge", "book_drain", "book", "book_even", "names_moved", "retire"]
    {
        assert!(methods.contains(needed), "{needed} missing from {methods:?}");
    }
    // Shared names that also answer Result<(), _> elsewhere must not pollute the set.
    for mixed in ["create", "delete", "remove", "disconnect"] {
        assert!(!methods.contains(mixed), "{mixed} is mixed and should be left out: {methods:?}");
    }
}

#[test]
fn the_application_tree_matches_on_every_conditional_write() {
    let root = crate::own_tree::whole();
    let files = crate::scan::repo_files(root).expect("ls-files");
    let problems = shape(root, &files, &crate::security::code(root, &files));
    assert_eq!(problems, Vec::<String>::new(), "{problems:?}");
}

#[test]
fn a_quote_a_comment_and_a_string_neither_hide_nor_pass_for_it() {
    at_the_edges(SEEN, Strings::Skipped, |text| !found(text).is_empty());
}
