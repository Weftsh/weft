use super::{TestFiles, dropped, on_a_free_port, shape, test_code};
use crate::scan::{Strings, at_the_edges};
use crate::temp_folder::TempFolder;

/// A file that only tests build, among those the tests below read, and one that ships.
const FOR_TESTS: bool = true;
const SHIPS: bool = false;

fn bound_in(all: bool, text: &str) -> Vec<usize> {
    on_a_free_port(&test_code(text, all))
}

fn dropped_in(all: bool, text: &str) -> Vec<usize> {
    dropped(&test_code(text, all))
}

/// As `bins/agent/src/client_tests.rs` had it five times.
const SEEN: &str =
    r#"let listener = std::net::TcpListener::bind(("127.0.0.1", weft_testkit::free_port())).unwrap();"#;

#[test]
fn refuses_a_bind_on_a_free_port_in_test_code() {
    assert_eq!(bound_in(FOR_TESTS, &format!("fn a() {{\n    {SEEN}\n}}\n")), [2]);
    let lines = "let a = tokio::net::TcpListener::bind((\n    address(\")\"), // the server's )\n    free_port(),\n))\n.await;";
    assert_eq!(bound_in(FOR_TESTS, lines), [1], "over several lines");
}

/// As `bins/agent/src/smoke_tests.rs` had it, and four other tests in their own words.
const GONE: &str = r#"let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();"#;

#[test]
fn refuses_a_listener_dropped_in_the_expression_that_reads_its_address() {
    for gone in [
        GONE,
        "let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();",
        "let nobody =\n    tokio::net::TcpListener::bind(\"127.0.0.1:0\").await.unwrap().local_addr().unwrap();",
        "ask(TcpListener::bind(\"[::1]:0\")?.local_addr()?);",
    ] {
        let line = 1 + gone.split("TcpListener").next().unwrap().matches('\n').count();
        assert_eq!(dropped_in(FOR_TESTS, gone), [line], "{gone}");
    }
    let lines = "let gone = TcpListener::bind(\"127.0.0.1:0\") // the kernel's; any\n    .unwrap()\n    .local_addr()\n    .unwrap();";
    assert_eq!(dropped_in(FOR_TESTS, lines), [1], "over several lines");
}

#[test]
fn passes_a_listener_that_is_kept() {
    for kept in [
        "let listener = TcpListener::bind(\"127.0.0.1:0\").unwrap();\nlet at = listener.local_addr().unwrap();",
        "let (a, b) = (TcpListener::bind(\"127.0.0.1:0\").unwrap(), other.local_addr().unwrap());",
        "let at = TcpListener::bind(\"127.0.0.1:0\").map(|kept| (kept.local_addr(), kept)).unwrap();",
        "let at = serve(TcpListener::bind(\"127.0.0.1:0\").unwrap()).local_addr();",
        "let same = TcpListener::bind(other.local_addr().unwrap()).unwrap();",
        "let same = TcpListener::bind(\"127.0.0.1:0\").unwrap().local_address();",
        &format!("// {GONE}"),
        &format!("const GONE: &str = r#\"{GONE}\"#;"),
    ] {
        assert_eq!(dropped_in(FOR_TESTS, kept), [0usize; 0], "{kept}");
    }
}

#[test]
fn reads_a_production_file_from_its_tests_on() {
    assert_eq!(bound_in(SHIPS, SEEN), [0usize; 0]);
    assert_eq!(bound_in(SHIPS, &format!("fn a() {{}}\n#[cfg(test)]\nmod tests {{\n{SEEN}\n}}\n")), [4]);
    assert_eq!(dropped_in(SHIPS, GONE), [0usize; 0]);
    assert_eq!(dropped_in(SHIPS, &format!("fn a() {{}}\n#[cfg(test)]\nmod tests {{\n{GONE}\n}}\n")), [4]);
}

#[test]
fn passes_what_ships_below_a_test_item() {
    let text = |line| {
        format!(
            "#[cfg(test)]\nfn early() {{\n    {line}\n}}\nfn ships() {{\n    {line}\n}}\n#[cfg(test)]\nmod tests {{\n{line}\n}}\n"
        )
    };
    assert_eq!(bound_in(SHIPS, &text(SEEN)), [3, 10]);
    assert_eq!(dropped_in(SHIPS, &text(GONE)), [3, 10]);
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
        assert_eq!(bound_in(FOR_TESTS, fine), [0usize; 0], "{fine}");
    }
}

#[test]
fn says_the_file_the_line_and_what_to_take_instead() {
    let dir = std::env::temp_dir().join(format!("weft-xtask-let-go-ports-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("bins/agent/src")).unwrap();
    let file = "bins/agent/src/client_tests.rs";
    std::fs::write(dir.join(file), format!("\n{SEEN}\n{GONE}\n")).unwrap();
    let found = shape(&dir, &[file.to_owned()], &TestFiles::these(&[file]));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(found.len(), 2, "{found:?}");
    for (at, said) in [(2, "weft_testkit::listener()"), (3, "weft_testkit::closed_port()")] {
        let problem = &found[at - 2];
        assert!(problem.starts_with(&format!("{file}:{at}: ")) && problem.contains(said), "{problem}");
    }
}

/// As it stood in `tests_marketplace_password.rs`, and passed, as in a file whose name says nothing of tests.
#[test]
fn refuses_a_port_let_go_of_in_every_file_that_only_tests_build() {
    let port =
        r#"let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();"#;
    let root = TempFolder::new("let-go-everywhere");
    for (names, module, file) in [
        ("crates/adapters/ssh/src/lib.rs", "tests", "crates/adapters/ssh/src/tests.rs"),
        (
            "crates/adapters/postgres/src/lib.rs",
            "tests_marketplace_password",
            "crates/adapters/postgres/src/tests_marketplace_password.rs",
        ),
        ("crates/adapters/s3/src/lib.rs", "stand_in", "crates/adapters/s3/src/stand_in.rs"),
        ("bins/control-plane/src/main.rs", "fixtures", "bins/control-plane/src/fixtures.rs"),
    ] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), format!("fn a() {{\n    {port}\n}}\n")).unwrap();
        let files = [names, file].map(str::to_owned);
        let found = |named: &str| {
            std::fs::write(root.join(names), named).unwrap();
            shape(&root, &files, &TestFiles::of(&root, &files).unwrap())
        };
        let of_tests = found(&format!("#[cfg(test)]\nmod {module};\n"));
        assert_eq!(of_tests.len(), 1, "{of_tests:?}");
        assert!(of_tests[0].starts_with(&format!("{file}:2: drops the listener")), "{of_tests:?}");
        assert_eq!(found(&format!("mod {module};\n")), Vec::<String>::new(), "{file} ships");
    }
}

#[test]
fn is_asked_the_hard_cases() {
    at_the_edges(SEEN, Strings::Skipped, |text| !bound_in(FOR_TESTS, text).is_empty());
    at_the_edges(GONE, Strings::Skipped, |text| !dropped_in(FOR_TESTS, text).is_empty());
}
