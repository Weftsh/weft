use std::path::Path;

use super::{Body, MINTING, SECRET_SETTINGS, SHAPES, found, lines, minted, unknown};
use crate::scan::{Strings, at_the_edges};

const HEX: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// A made-up key of a shape at exactly its least length, or one character short of it.
fn sample(prefix: &str, body: &Body, short: usize) -> String {
    let filled =
        |with: &str, least: usize| format!("{prefix}{}", with.repeat(least).split_at(least - short).0);
    match body {
        Body::Hex(least) => filled("a", *least),
        Body::Alphanumeric(least) | Body::UrlSafe(least) => filled("b", *least),
        Body::Capitals(least) => filled("C", *least),
        Body::Signed => format!("{prefix}team_a.prj_1.production.{}", HEX.split_at(64 - short).0),
    }
}

#[test]
fn every_shape_is_caught_at_its_length_and_a_shorter_stand_in_is_not() {
    for (prefix, body) in &SHAPES {
        for around in ["{}", "token: {}", "x = \"{}\";", "https://x:{}@host/", "Authorization: Bearer {}\r"] {
            let line = around.replace("{}", &sample(prefix, body, 0));
            assert_eq!(lines(line.as_bytes()), [1], "{prefix} was not caught in {around}");
        }
        assert!(
            lines(sample(prefix, body, 1).as_bytes()).is_empty(),
            "{prefix} is caught when shorter than a key"
        );
    }
}

#[test]
fn a_secret_setting_with_a_whole_value_is_caught_however_it_is_written() {
    for name in SECRET_SETTINGS {
        for written in
            ["{n}={v}", "export {n}='{v}'", "{n}: \"{v}\"", "  \"{n}\": \"{v}\",", "set(\"{n}\", \"{v}\")"]
        {
            let line = written.replace("{n}", name).replace("{v}", HEX);
            assert_eq!(lines(line.as_bytes()), [1], "{line}");
        }
    }
    for fine in [
        "WEFT_TOKEN=$(openssl rand -hex 32)",
        "WEFT_SECRET_KEY=00ff",
        &format!("WEFT_RELEASE_PUBLIC_KEY={HEX}"),
    ] {
        assert!(lines(fine.as_bytes()).is_empty(), "{fine}");
    }
}

#[test]
fn a_private_keys_first_line_is_caught_and_a_public_ones_is_not() {
    for kind in ["", "RSA ", "OPENSSH ", "ENCRYPTED "] {
        let line = format!("a\nb {}BEGIN {kind}PRIVATE {}\nMIIE", "-----", "KEY-----");
        assert_eq!(lines(line.as_bytes()), [2], "{line}");
    }
    assert!(lines(format!("{}BEGIN PUBLIC {}", "-----", "KEY-----").as_bytes()).is_empty());
}

#[test]
fn every_line_with_one_is_named_and_ordinary_code_is_left_alone() {
    let key = sample(SHAPES[0].0, &SHAPES[0].1, 0);
    assert_eq!(lines(format!("a\n{key} {key}\n\nb {key}").as_bytes()), [2, 4]);
    for fine in [
        "let key = std::env::var(\"AWS_ACCESS_KEY_ID\")?;",
        "// a short ghp_ mention is not a token",
        "checksum = \"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\"",
        "\"wbt_test_token_000001\"",
        "wsa1.team_a.srv_1.00abff",
    ] {
        assert!(lines(fine.as_bytes()).is_empty(), "{fine}");
    }
}

#[test]
fn a_file_that_is_not_text_or_has_an_accent_in_its_name_is_read_too() {
    let dir = std::env::temp_dir().join(format!("weft-xtask-secret-shapes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let key = sample(SHAPES[0].0, &SHAPES[0].1, 0);
    std::fs::write(dir.join("clé.log"), [b"\xff\xfe\n", key.as_bytes()].concat()).unwrap();
    let git = crate::test_programs::program("git").args(["init", "-q"]).current_dir(&dir).status().unwrap();
    assert!(git.success());
    let files = crate::scan::repo_files(&dir).unwrap();
    let mut problems = found(&dir, &files);
    problems.extend(found(&dir, &["taken-away.txt".to_owned()]));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("clé.log:2: "), "{}", problems[0]);
}

/// A tree whose code mints the five kinds there are, each as it is written there, and `more` in one more file.
fn refused(file: &str, more: &str) -> Vec<String> {
    let known = "const A: &str = \"wak1\";\nconst B: &str = \"wak2\";\nconst C: &str = \"wsa1.\";\n\
                 const D: &str = \"wse1\";\nfn token() -> String {\n    format!(\"wbt_{}\", hex())\n}\n";
    let tree = [("crates/domain/src/known.rs", known), (file, more)];
    let files = tree.map(|(file, _)| file.to_owned());
    unknown(&files, |file| Some(tree.iter().find(|(there, _)| *there == file)?.1.to_owned()))
}

/// The two forms keys are minted in, of kinds there are not.
const NEW: [&str; 2] =
    ["const KIND: &str = \"wzz1.\";", "fn new() -> String {\n    format!(\"wzz_{}\", hex())\n}"];

#[test]
fn a_kind_of_key_it_does_not_know_is_refused_wherever_keys_are_minted() {
    for (new, kind) in NEW.into_iter().chain(["const KIND: &str = \"wzz1\";"]).zip(["wzz1", "wzz", "wzz1"]) {
        for dir in MINTING {
            let file = format!("{dir}new.rs");
            let said = format!(
                "{file}: mints keys that start with `{kind}`: add their shape to xtask/src/secret_shapes.rs"
            );
            assert_eq!(refused(&file, new), [said]);
            let in_tests = format!("fn a() {{}}\n\n#[cfg(test)]\nmod tests {{\n    {new}\n}}\n");
            assert!(refused(&file, &in_tests).is_empty(), "{in_tests}");
        }
        assert!(refused("crates/domain/src/new_tests.rs", new).is_empty());
        assert!(refused("crates/ports/src/new.rs", new).is_empty());
    }
    let public = "const CLIENT_PREFIX: &str = \"wmc1.\";";
    assert!(refused("crates/domain/src/oauth.rs", public).is_empty());
}

#[test]
fn finding_too_few_kinds_is_refused_as_reading_none() {
    let files = ["crates/domain/src/a.rs".to_owned()];
    let four = "[\"wak1\", \"wak2\", \"wsa1\", \"wse1\", \"wmc1\"]";
    for (text, found) in [("fn a() {}", "found 0 kinds"), (four, "found 4 kinds")] {
        let problems = unknown(&files, |_| Some(text.to_owned()));
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains(found) && problems[0].contains("no longer reads"), "{problems:?}");
    }
}

#[test]
fn is_asked_the_hard_cases() {
    for new in NEW {
        at_the_edges(new, Strings::Read("a key's kind is written in a string"), |text| {
            !refused("crates/domain/src/new.rs", text).is_empty()
        });
    }
}

/// `cargo xtask check` takes this look at every change, so none has to start this test.
#[test]
fn every_kind_weft_mints_is_known() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let problems = minted(root, &crate::scan::repo_files(root).unwrap());
    assert!(problems.is_empty(), "{problems:?}");
}

/// The rules that read code for a secret printed, or compared with `==`, know a secret by its name. One list, so that
/// a name added for one is not left out of the other.
#[test]
fn the_rules_that_know_a_secret_by_its_name_know_the_same_names() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for rule in [".semgrep/secret-compared-with-eq.yml", ".unslop/ast-grep/rules/secret-in-log.yml"] {
        let text = std::fs::read_to_string(root.join(rule)).unwrap();
        for name in [
            "token",
            "secret",
            "password",
            "passphrase",
            "api_key",
            "private_key",
            "secret_key",
            "server_key",
        ] {
            let listed = text
                .lines()
                .any(|line| line.contains("regex:") && line.split(['(', '|', ')']).any(|word| word == name));
            assert!(listed, "{rule} does not know `{name}`");
        }
    }
}
