use super::*;
use crate::scan::{Strings, at_the_edges};
use crate::temp_folder::TempFolder;

/// What is refused of a repository that holds `files`.
fn refused(files: &[(&str, &str)]) -> Vec<String> {
    let root = TempFolder::new("guide-settings");
    for (file, text) in files {
        let at = root.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    shape(&root, &files.iter().map(|(file, _)| (*file).to_owned()).collect::<Vec<_>>())
}

/// Whether a guide may name `setting` beside `code`, in `file`.
fn may_name(setting: &str, file: &str, code: &str) -> bool {
    refused(&[("docs/guide.md", setting), (file, code)]).is_empty()
}

const READER: &str = "fn port() -> Option<String> {\n    std::env::var(\"WEFT_PORT\").ok()\n}\n";

#[test]
fn refuses_a_name_that_nothing_reads_with_its_file_and_line() {
    for guide in ["README.md", "web/app-sdk/README.md", "skills/weft/SKILL.md", "docs/guide.md"] {
        let text = "# Weft\n\nSet `WEFT_PORT`,\nthen `WEFT_HARBOUR=1`.\n";
        let found = refused(&[(guide, text), ("bins/router/src/main.rs", READER)]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with(&format!("{guide}:4: nothing in Weft reads `WEFT_HARBOUR`")),
            "{found:?}"
        );
    }
}

#[test]
fn asks_nothing_of_the_other_documents() {
    for other in ["docs/working/gates.md", "docs/decisions/0001-a.md", "CHANGELOG.md", "docs/openapi.json"] {
        assert_eq!(refused(&[(other, "`WEFT_HARBOUR`")]), Vec::<String>::new());
    }
}

#[test]
fn finds_a_name_in_every_place_and_language_that_reads_settings() {
    for (file, code) in [
        ("bins/router/src/main.rs", READER),
        ("crates/a/src/lib.rs", "const ENV: &str = \"A=1\\nWEFT_PORT={}\";"),
        ("install/server.sh", "port=${WEFT_PORT:-80}\n"),
        ("tools/a.py", "os.environ.get('WEFT_PORT')\n"),
        ("tools/e2e/systemctl", "echo \"$WEFT_PORT\"\n"),
        ("web/app-sdk/src/client.mjs", "const port = process.env.WEFT_PORT;\n"),
        (".github/workflows/ci.yml", "env:\n  WEFT_PORT: 80\n"),
    ] {
        assert!(may_name("`WEFT_PORT`", file, code), "{file}");
    }
    assert!(!may_name("`WEFT_PORT`", "web/site/src/a.mjs", "process.env.WEFT_PORT;\n"));
}

#[test]
fn a_name_that_only_a_test_reads_is_not_read() {
    for (file, code) in [
        ("crates/a/src/a_tests.rs", READER),
        ("crates/a/src/tests.rs", READER),
        ("bins/router/tests/lines.rs", READER),
        ("tools/lib/a_test.py", "os.environ['WEFT_PORT']\n"),
        ("tools/lib/a_test.sh", "echo $WEFT_PORT\n"),
        ("tools/walk/a.test.mjs", "process.env.WEFT_PORT;\n"),
        (
            "crates/a/src/lib.rs",
            "fn a() {}\n#[cfg(test)]\nmod tests {\n    const A: &str = \"WEFT_PORT\";\n}\n",
        ),
    ] {
        assert!(!may_name("`WEFT_PORT`", file, code), "{file}");
    }
}

#[test]
fn a_name_that_only_a_comment_has_is_not_read() {
    for (file, code) in [
        ("crates/a/src/lib.rs", "/// `WEFT_PORT` was read here.\nfn a() {} // WEFT_PORT\n/* WEFT_PORT */\n"),
        ("tools/a.mjs", "// WEFT_PORT\nrun();\n"),
        ("install/server.sh", "# WEFT_PORT\nrun # WEFT_PORT\n"),
        ("tools/a.py", "run()  # WEFT_PORT\n"),
        (".github/workflows/ci.yml", "on: push # WEFT_PORT\n"),
    ] {
        assert!(!may_name("`WEFT_PORT`", file, code), "{file}");
    }
}

#[test]
fn is_asked_the_hard_cases() {
    let strings = Strings::Read("the name of a setting is in one, where the environment is read");
    at_the_edges("let port = std::env::var(\"WEFT_PORT\");", strings, |text| {
        may_name("`WEFT_PORT`", "crates/a/src/lib.rs", text)
    });
}

#[test]
fn a_star_stands_for_the_rest_of_a_name_that_is_read() {
    let code = "const KEY: &str = \"WEFT_ROUTE53_KEY\";";
    assert!(may_name("`WEFT_ROUTE53_*`", "crates/a/src/lib.rs", code));
    let found = refused(&[("docs/guide.md", "`WEFT_ROUTE66_*`"), ("crates/a/src/lib.rs", code)]);
    assert!(found.len() == 1 && found[0].contains("`WEFT_ROUTE66_*`"), "{found:?}");
    // Bold, and so a whole name.
    assert!(!may_name("**WEFT_ROUTE53**", "crates/a/src/lib.rs", code));
}

#[test]
fn compares_whole_names() {
    for longer in ["WEFT_DOMAIN_RESOLVER", "OLD_WEFT_DOMAIN", "WEFT_DOMAINS"] {
        let code = format!("const A: &str = \"{longer}\";");
        assert!(!may_name("`WEFT_DOMAIN`", "crates/a/src/lib.rs", &code), "{longer}");
    }
    assert!(!may_name("`WEFT_DOMAIN_RESOLVER`", "crates/a/src/lib.rs", "const A: &str = \"WEFT_DOMAIN\";"));
}

/// `docs/self-hosting.md`, line 318, until 30 December 2026: the control plane did not start after it.
const IN_THE_AGENTS_FOLDER: &str =
    "echo SSL_CERT_FILE=/etc/weft/authorities.pem | sudo tee -a /etc/weft/control-plane.env > /dev/null";

#[test]
fn refuses_a_file_for_the_control_plane_in_the_folder_its_user_cannot_enter() {
    let found = refused(&[("docs/guide.md", &format!("```sh\n{IN_THE_AGENTS_FOLDER}\n```\n"))]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("docs/guide.md:2: `/etc/weft/authorities.pem` "), "{found:?}");
    for (line, path) in [
        ("SSL_CERT_FILE=\"/etc/weft/a.pem\"", "/etc/weft/a.pem"),
        ("echo 'SSL_CERT_FILE=/etc/weft/a.pem' >> $settings", "/etc/weft/a.pem"),
        ("Environment=SSL_CERT_FILE='/etc/weft/tls/a.pem'", "/etc/weft/tls/a.pem"),
        ("Set `SSL_CERT_FILE=/etc/weft/a.pem`, and start it again.", "/etc/weft/a.pem"),
        ("file=/etc/weft/a.pem; echo SSL_CERT_FILE=$file", "/etc/weft/a.pem"),
        ("folder=/etc/weft", "/etc/weft"),
        ("folder=\"/etc/weft\" && cp a.pem $folder", "/etc/weft"),
    ] {
        assert_eq!(shut_to_the_control_plane(line), [path], "{line}");
    }
}

#[test]
fn leaves_alone_the_agents_files_the_settings_and_the_control_planes_own_folder() {
    for line in [
        "echo SSL_CERT_FILE=/etc/weft-control-plane/a.pem | sudo tee -a /etc/weft/control-plane.env > /dev/null",
        "echo SSL_CERT_FILE=/etc/weft/a.pem | sudo tee -a /etc/weft/agent.env > /dev/null",
        "EnvironmentFile=/etc/weft/control-plane.env",
        "export WEFT_TOKEN=$(sudo cat /etc/weft/token)",
        "`/etc/weft` is not that place",
    ] {
        assert_eq!(shut_to_the_control_plane(line), Vec::<&str>::new(), "{line}");
    }
}

#[test]
fn every_setting_the_guides_of_this_repository_name_is_read() {
    let root = crate::own_tree::whole();
    let files = crate::scan::repo_files(root).unwrap();
    for guide in GUIDES {
        assert!(files.iter().any(|file| file == guide), "{guide} is gone: say in GUIDES where it went");
    }
    assert_eq!(shape(root, &files), Vec::<String>::new());
}
