use super::{TestFiles, modules};
use crate::scan::{Strings, at_the_edges};

fn unnamed_in(sources: &[(&str, &str)]) -> Vec<String> {
    let sources: Vec<_> = sources.iter().map(|(file, text)| (*file, modules(text))).collect();
    TestFiles::among(&sources).unnamed().to_vec()
}

/// The end of `crates/adapters/stripe/src/lib.rs` as it was on 4ae64e29, where four tests had never run.
const STRIPE: &str = "#[cfg(test)]\n#[cfg(feature = \"stripe\")]\n#[path = \"account_tests.rs\"]\nmod account_tests;\n\
    #[cfg(test)]\n#[path = \"adapter_tests.rs\"]\nmod adapter_tests;\n\
    #[cfg(test)]\n#[path = \"events_tests.rs\"]\nmod events_tests;\n\
    #[cfg(test)]\n#[path = \"tests.rs\"]\nmod tests;\n";

fn stripe(lib: &str) -> Vec<String> {
    unnamed_in(&[
        ("crates/adapters/stripe/src/account_tests.rs", ""),
        ("crates/adapters/stripe/src/adapter_tests.rs", ""),
        ("crates/adapters/stripe/src/customer_tests.rs", ""),
        ("crates/adapters/stripe/src/events_tests.rs", ""),
        ("crates/adapters/stripe/src/lib.rs", lib),
        ("crates/adapters/stripe/src/promo_tests.rs", "use super::tests::make;\n"),
        ("crates/adapters/stripe/src/tests.rs", "#[path = \"customer_tests.rs\"]\nmod customer_tests;\n"),
    ])
}

#[test]
fn refuses_the_tests_of_promotion_codes_that_no_module_named() {
    assert_eq!(stripe(STRIPE), ["crates/adapters/stripe/src/promo_tests.rs"]);
    let named = format!("{STRIPE}#[cfg(test)]\n#[path = \"promo_tests.rs\"]\nmod promo_tests;\n");
    assert!(stripe(&named).is_empty());
}

#[test]
fn a_mod_in_a_comment_names_nothing() {
    for comment in ["// mod promo_tests;\n", "/*\nmod promo_tests;\n*/\n", "/// mod promo_tests;\n"] {
        assert_eq!(stripe(&format!("{STRIPE}{comment}")), ["crates/adapters/stripe/src/promo_tests.rs"]);
    }
}

/// A quote in a comment opens no string, and one in a char literal opens none either: what comes after is read as it is.
#[test]
fn a_quote_in_a_comment_or_a_char_hides_no_mod_and_shows_none() {
    let promo = "#[path = \"promo_tests.rs\"]\nmod promo_tests;\n";
    for before in [
        "// it's \"\n",
        "/* \" */\n",
        "/* it's /* \" */ '\"' */\n",
        "const C: char = '\"';\n",
        "const B: u8 = b'\"';\n",
        "const S: &str = \"/* // \\\"\";\n",
        "const R: &str = r#\"/* \" \"#;\n",
    ] {
        assert!(stripe(&format!("{STRIPE}{before}{promo}")).is_empty(), "{before}");
        let commented = format!("{STRIPE}{before}/*\n{promo}*/\n");
        assert_eq!(stripe(&commented), ["crates/adapters/stripe/src/promo_tests.rs"], "{before}");
    }
}

#[test]
fn a_mod_in_a_string_names_nothing() {
    for (open, close) in [("\"", "\""), ("r#\"", "\"#"), ("b\"", "\"")] {
        let lib = format!("{STRIPE}const F: &str = {open}\nmod promo_tests;\n{close};\n");
        assert_eq!(stripe(&lib), ["crates/adapters/stripe/src/promo_tests.rs"], "{open}");
    }
    let path = "const F: &str = r#\"\n#[path = \"promo_tests.rs\"]\n\"#;\nmod other;\n";
    assert_eq!(stripe(&format!("{STRIPE}{path}")), ["crates/adapters/stripe/src/promo_tests.rs"]);
}

#[test]
fn is_asked_the_hard_cases() {
    at_the_edges("#[path = \"promo_tests.rs\"]\nmod promo_tests;", Strings::Skipped, |text| {
        stripe(&format!("{STRIPE}{text}")).is_empty()
    });
}

/// Cargo finds `src/bin/<name>.rs` and `src/bin/<name>/main.rs`, and nothing else below `src/bin/`.
#[test]
fn a_binarys_own_folder_holds_only_what_a_mod_names() {
    let found = unnamed_in(&[
        ("bins/a/src/bin/other.rs", ""),
        ("bins/a/src/bin/tool/forgotten.rs", ""),
        ("bins/a/src/bin/tool/main.rs", "mod named;\n"),
        ("bins/a/src/bin/tool/named.rs", ""),
        ("bins/a/src/bin/tool/sub/main.rs", ""),
        ("bins/a/src/bin/tool/x_tests.rs", ""),
    ]);
    assert_eq!(
        found,
        [
            "bins/a/src/bin/tool/forgotten.rs",
            "bins/a/src/bin/tool/sub/main.rs",
            "bins/a/src/bin/tool/x_tests.rs"
        ]
    );
}

#[test]
fn finds_a_modules_file_where_rust_does() {
    let named = [
        ("bins/a/src/main.rs", "mod one;\npub mod two;\npub(crate) mod three;\n"),
        ("bins/a/src/one.rs", "mod below;\n"),
        ("bins/a/src/one/below.rs", ""),
        ("bins/a/src/two/mod.rs", "mod beside;\n"),
        ("bins/a/src/two/beside.rs", ""),
        (
            "bins/a/src/three.rs",
            "#[cfg(test)]\n#[path = \"../../b/src/shared.rs\"]\n// Said twice.\nmod other;\n",
        ),
        ("bins/b/src/shared.rs", ""),
        ("bins/b/src/lib.rs", ""),
        ("bins/b/src/bin/tool.rs", ""),
        ("xtask/src/security/a_check.rs", "#[path = \"a_check_tests.rs\"]\nmod tests;\n"),
        ("xtask/src/security/a_check_tests.rs", ""),
    ];
    assert!(unnamed_in(&named).is_empty(), "{:?}", unnamed_in(&named));
}

/// `mod tests;` in `one.rs` is `one/tests.rs`: the `tests.rs` beside it is another file, which nothing names.
#[test]
fn a_mod_names_one_file_and_no_other_of_the_same_name() {
    let found = unnamed_in(&[
        ("bins/a/src/lib.rs", "mod one;\n"),
        ("bins/a/src/one.rs", "mod tests;\n"),
        ("bins/a/src/one/tests.rs", ""),
        ("bins/a/src/tests.rs", ""),
    ]);
    assert_eq!(found, ["bins/a/src/tests.rs"]);
}

#[test]
fn a_path_belongs_to_the_next_module_alone() {
    let found = unnamed_in(&[
        ("bins/a/src/lib.rs", "#[path = \"x_tests.rs\"]\nmod tests;\nmod y;\n"),
        ("bins/a/src/x_tests.rs", ""),
        ("bins/a/src/y.rs", ""),
        ("xtask/src/security/z_tests.rs", ""),
    ]);
    assert_eq!(found, ["xtask/src/security/z_tests.rs"]);
}
