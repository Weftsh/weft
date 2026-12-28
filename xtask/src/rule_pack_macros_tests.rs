use super::{Opened, opened};
use crate::temp_folder::TempFolder;

fn calls(text: &str) -> Option<String> {
    opened(text).map(|(opened, _)| opened)
}

#[test]
fn a_call_in_a_macro_is_read_as_the_call_it_is() {
    let same = |macros: &str, plain: &str| {
        assert_eq!(calls(macros).as_deref(), Some(plain));
        assert_eq!(macros.len(), plain.len(), "no letter moves");
    };
    // The rule of #1607 knew the call and passed it in here, as runc's tests had it: its review, mended by #1625.
    same(
        "assert_eq!(saved(&script, dir.path(), Duration::from_millis(500)), LOGGED);",
        "assert_eq (saved(&script, dir.path(), Duration::from_millis(500)), LOGGED);",
    );
    // The review of #1625, on the same rule: a limit in a struct.
    same(
        "assert!(fetched(GitSource { within: Duration::from_secs(3), ..GitSource::new(base) }));",
        "assert (fetched(GitSource { within: Duration::from_secs(3), ..GitSource::new(base) }));",
    );
    // The review of #1517: every team's rows, read in a `try_join!`.
    same("tokio::try_join!(self.servers.moving())?;", "tokio::try_join (self.servers.moving())?;");
    same("vec![tokio::spawn(one()), two[0]]", "vec (tokio::spawn(one()), two[0])");
    // One in another, over lines, with a bracket and a macro in a string or a comment.
    same(
        "assert!(\n    // not assert!(\n    said(format!(\"a) {x}, vec![\", x = y(\"é\"))), \"why!(\"\n);",
        "assert (\n    // not assert!(\n    said(format (\"a) {x}, vec![\", x = y(\"é\"))), \"why!(\"\n);",
    );
}

#[test]
fn a_traced_line_is_read_without_the_marks_only_tracing_knows() {
    assert_eq!(
        calls("tracing::warn!(target: \"weft\", error = %said(), ?kind, left = a % b, \"kept\");").as_deref(),
        Some("tracing::warn (        \"weft\", error =  said(),  kind, left = a % b, \"kept\");")
    );
    assert_eq!(
        calls("info!(rows = read(id)?, \"read\");").as_deref(),
        Some("info (rows = read(id)?, \"read\");")
    );
}

#[test]
fn what_takes_no_expressions_or_no_more_than_names_stays_as_it_is() {
    for text in [
        "matches!(it, Some(1 | 2) if ready)",
        "tokio::select! { one = a() => {} }",
        "json!({ \"a\": b() })",
        "let four = vec![zero(); 4];",
        "macro_rules! assert { () => {} }",
        "if left != right && !assert(x()) {}",
        "// assert!(x())",
        "let words = r#\"assert!(x())\"#;",
        "assert!(never_closed(",
        "assert!(done, \"{why} (at the end)\");",
    ] {
        assert_eq!(calls(text), None, "{text}");
    }
}

#[test]
fn the_rest_of_the_file_stays_for_a_rule_that_looks_there() {
    // The review of #1661: `clock-begun-by-hand` needs `loop_places` somewhere in the file, and passed this `timeout`
    // while the functions without a macro were left out.
    let text = "fn uses(&self) {\n    let of = &self.loop_places; // é\n}\n\
                async fn joined() {\n    tokio::try_join!(tokio::time::timeout(LIMIT, one.read()), one.other());\n}\n";
    let (read, given) = opened(text).unwrap();
    assert_eq!(read, text.replace("try_join!", "try_join "));
    assert_eq!(
        given.iter().map(|at| &text[at.clone()]).collect::<Vec<_>>(),
        ["(tokio::time::timeout(LIMIT, one.read()), one.other()"]
    );
}

#[test]
fn what_matches_looks_at_is_read_and_its_pattern_is_not() {
    let same = |macros: &str, plain: &str| {
        assert_eq!(calls(macros).as_deref(), Some(plain));
        assert_eq!(macros.len(), plain.len(), "no letter moves");
    };
    // The review of #1661: passed here, and found in `assert_eq!`.
    same(
        "assert!(matches!(v.as_str().unwrap_or(\"error\"), \"x\"));",
        "assert (matches (v.as_str().unwrap_or(\"error\")     ));",
    );
    same(
        "matches!(\n    said(a, b),\n    Some(\"é\") if c == vec![d()]\n)",
        "matches (\n    said(a, b) \n                                \n)",
    );
    // A comma between types ends no argument.
    same(
        "matches!(a.collect::<Map<_, fn() -> B, C>>().len(), 1)",
        "matches (a.collect::<Map<_, fn() -> B, C>>().len()   )",
    );
    assert_eq!(calls("matches!(it, Some(x) if y(x))"), None, "nothing is called in what it looks at");
}

#[test]
fn only_what_has_such_a_macro_is_read_and_only_what_is_in_it_is_told() {
    let tree = TempFolder::new("macros");
    std::fs::create_dir_all(tree.join("a")).unwrap();
    std::fs::create_dir_all(tree.join(".pack")).unwrap();
    for (file, text) in [
        ("a/with.rs", "\nfn a() { b(); assert!(b()); }"),
        ("a/without.rs", "fn a() { b(); }"),
        ("a/x.py", "assert!(b())"),
        (".pack/rule.yml", "id: x"),
    ] {
        std::fs::write(tree.join(file), text).unwrap();
    }
    let files = ["a/with.rs", "a/without.rs", "a/x.py", "a/gone.rs", ".pack/rule.yml"].map(str::to_owned);
    let read = Opened::of(&tree, &files, ".pack/").unwrap();
    let at = read.path().to_owned();
    assert_eq!(std::fs::read_to_string(at.join("a/with.rs")).unwrap(), "\nfn a() { b(); assert (b()); }");
    assert!(at.join(".pack/rule.yml").is_file());
    assert!(
        !at.join("a/without.rs").exists() && !at.join("a/x.py").exists() && !at.join("a/gone.rs").exists()
    );

    let hit = |start: usize, end: usize| {
        format!(
            r#"{{"text":"b()","range":{{"byteOffset":{{"start":{start},"end":{end}}},"start":{{"line":1}}}},"file":"a/with.rs","message":"No b","ruleId":"no-b"}}"#
        )
    };
    let told = read.found(&format!("{}\n{}\n", hit(10, 13), hit(23, 26))).unwrap();
    assert_eq!(
        told,
        ["a/with.rs:2: no-b: No b\n    b()"],
        "the first is in no macro, and was found in the tree"
    );
    assert!(read.found(r#"{"file":"a/with.rs"}"#).is_err(), "what cannot be placed is not passed over");
    drop(read);
    assert!(!at.exists());
}
