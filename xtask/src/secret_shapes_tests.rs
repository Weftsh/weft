use std::path::Path;

use super::{Body, SECRET_SETTINGS, SHAPES, found, lines};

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
    let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(&dir).status().unwrap();
    assert!(git.success());
    let files = crate::scan::repo_files(&dir).unwrap();
    let mut problems = found(&dir, &files);
    problems.extend(found(&dir, &["taken-away.txt".to_owned()]));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("clé.log:2: "), "{}", problems[0]);
}

/// A new kind of key minted anywhere in the code needs its shape above, or a line here that says it is public.
#[test]
fn mints_no_key_this_cannot_see() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let public = ["wmc1"];
    let mut kinds: Vec<(String, String)> = Vec::new();
    for file in crate::scan::repo_files(root).unwrap() {
        let minting = ["crates/domain/src/", "crates/adapters/crypto/src/", "crates/application/src/"];
        if !file.ends_with(".rs")
            || file.ends_with("_tests.rs")
            || !minting.iter().any(|dir| file.starts_with(dir))
        {
            continue;
        }
        let text = std::fs::read_to_string(root.join(&file)).unwrap();
        let text = text.split("#[cfg(test)]").next().unwrap();
        for (at, _) in text.match_indices("\"w") {
            let word: String = text[at + 1..].chars().take_while(char::is_ascii_alphanumeric).collect();
            let next = text[at + 1 + word.len()..].chars().next();
            let versioned = word.len() == 4
                && word.ends_with(|c: char| c.is_ascii_digit())
                && matches!(next, Some('"' | '.'));
            let filled = word.len() == 3 && text[at + 1 + word.len()..].starts_with("_{");
            if (versioned || filled) && !public.contains(&word.as_str()) {
                kinds.push((word, file.clone()));
            }
        }
    }
    kinds.sort();
    kinds.dedup_by(|a, b| a.0 == b.0);
    assert!(kinds.len() >= 5, "the kinds Weft mints were not found: {kinds:?}");
    for (kind, file) in kinds {
        let known = SHAPES.iter().any(|(prefix, _)| prefix.trim_end_matches(['.', '_']) == kind);
        assert!(
            known,
            "{file} mints keys that start with `{kind}`: add their shape to xtask/src/secret_shapes.rs"
        );
    }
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
