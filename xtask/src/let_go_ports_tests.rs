use super::{bound_in, shape};

/// As `bins/agent/src/client_tests.rs` had it five times.
const SEEN: &str =
    r#"let listener = std::net::TcpListener::bind(("127.0.0.1", weft_testkit::free_port())).unwrap();"#;

#[test]
fn refuses_a_bind_on_a_free_port_in_test_code() {
    for file in [
        "bins/agent/src/client_tests.rs",
        "crates/adapters/ssh/src/tests.rs",
        "crates/ports/tests/ports.rs",
        "crates/testkit/src/image_builder.rs",
        "crates/features/src/steps/pool.rs",
    ] {
        assert_eq!(bound_in(file, &format!("fn a() {{\n    {SEEN}\n}}\n")), [2], "{file}");
    }
    let lines = "let a = tokio::net::TcpListener::bind((\n    address(\")\"), // the server's )\n    free_port(),\n))\n.await;";
    assert_eq!(bound_in("bins/router/src/x_tests.rs", lines), [1], "over several lines");
}

#[test]
fn reads_a_production_file_from_its_tests_on() {
    let file = "bins/agent/src/app_ports.rs";
    assert_eq!(bound_in(file, SEEN), [0usize; 0]);
    assert_eq!(bound_in(file, &format!("fn a() {{}}\n#[cfg(test)]\nmod tests {{\n{SEEN}\n}}\n")), [4]);
}

#[test]
fn passes_a_port_kept_for_another_program_and_a_line_that_is_no_code() {
    for fine in [
        "let port = free_port();\nlet before = TcpListener::bind((\"127.0.0.1\", port)).unwrap();",
        "let listener = weft_testkit::listener();\nlet port = weft_testkit::free_port();",
        "let free = (0..200).find_map(|_| at(weft_testkit::free_port()).ok());",
        "(TcpListener::bind(\"127.0.0.1:0\").unwrap(), free_port())",
        "rebind(free_port());",
        &format!("// {SEEN}"),
        &format!("const SEEN: &str = r#\"{SEEN}\"#;"),
    ] {
        assert_eq!(bound_in("bins/router/src/x_tests.rs", fine), [0usize; 0], "{fine}");
    }
}

#[test]
fn says_the_file_the_line_and_what_to_take_instead() {
    let dir = std::env::temp_dir().join(format!("weft-xtask-let-go-ports-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("bins/agent/src")).unwrap();
    let file = "bins/agent/src/client_tests.rs";
    std::fs::write(dir.join(file), format!("\n{SEEN}\n")).unwrap();
    let found = shape(&dir, &[file.to_owned()]);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with(&format!("{file}:2: ")), "{}", found[0]);
    assert!(found[0].contains("weft_testkit::listener()"), "{}", found[0]);
}
