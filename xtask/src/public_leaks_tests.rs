use super::{
    BANNED_DOMAIN_HASHES, banned, banned_hostnames, docs_and_tests, ipv4::ipv4_allowed,
    ipv4::public_ipv4_literals, ipv6::public_ipv6_literals, scan_file, sha256_domain, shape,
};
use crate::only_tests_build::TestFiles;
use std::path::PathBuf;

/// Build a dotted quad at runtime so the source never holds an unallowlisted public IPv4 literal.
fn dotted(a: u8, b: u8, c: u8, d: u8) -> String {
    format!("{a}.{b}.{c}.{d}")
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xtask-public-leaks-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Synthetic banned set for unit tests (`tenant-example.test`), never the production digest list.
fn synthetic_banned() -> [[u8; 32]; 1] {
    [sha256_domain("tenant-example.test")]
}

/// For a test that needs no file but by its name.
fn none() -> TestFiles {
    TestFiles::these(&[])
}

#[test]
fn rfc5737_and_private_ranges_pass() {
    for ok in [
        "192.0.2.1",
        "198.51.100.7",
        "203.0.113.9",
        "10.0.0.1",
        "172.16.5.5",
        "192.168.1.1",
        "127.0.0.1",
        "169.254.1.1",
        "100.64.0.1",
        "0.0.0.0",
        "255.255.255.255",
        "255.255.255.0",
    ] {
        let octets: [u8; 4] =
            ok.split('.').map(|p| p.parse().unwrap()).collect::<Vec<_>>().try_into().unwrap();
        assert!(ipv4_allowed(&octets), "{ok}");
        assert!(public_ipv4_literals(ok).is_empty(), "{ok}");
    }
}

#[test]
fn public_ipv4_is_rejected_unless_allowlisted() {
    // Outside RFC 5737: 203.0.114/24 and 198.51.102/24 (adjacent, synthetic; octets via dotted()).
    let bad_a = dotted(203, 0, 114, 1);
    let bad_b = dotted(198, 51, 102, 1);
    assert_eq!(public_ipv4_literals(&format!("server {bad_a} answered")), vec![bad_a]);
    assert_eq!(public_ipv4_literals(&format!("peer {bad_b}")), vec![bad_b]);
    assert!(public_ipv4_literals("resolver 1.1.1.1:53").is_empty());
    assert!(public_ipv4_literals("also 8.8.8.8 and 9.9.9.9").is_empty());
    assert!(public_ipv4_literals("fake public 95.217.0.10").is_empty());
    assert!(public_ipv4_literals("cloudflare 104.16.0.5").is_empty());
}

#[test]
fn trailing_dot_on_ipv4_still_matches() {
    let bad = dotted(203, 0, 114, 1);
    assert_eq!(public_ipv4_literals(&format!("points at {bad}.")), [bad.as_str()], "sentence-ending period");
    assert_eq!(public_ipv4_literals(&format!("FQDN {bad}. next")), [bad.as_str()], "FQDN trailing dot");
}

#[test]
fn finds_an_address_however_it_is_written() {
    let (bad, dashes) = (dotted(203, 0, 114, 1), "203-0-114-1");
    let octets = "203, 0, 114, 1";
    for line in [
        format!("open http://{bad}.sslip.io/"),
        format!("open http://{dashes}.sslip.io/"),
        format!("open http://shop-{dashes}.sslip.io/"),
        format!("the host ip-{dashes} answered"),
        format!("IpAddr::from([{octets}])"),
        format!("Ipv4Addr::from([{octets}])"),
        format!("Ipv4Addr::new({octets})"),
        format!("::ffff:{bad}"),
    ] {
        assert_eq!(public_ipv4_literals(&line), [bad.as_str()], "{line}");
    }
    for line in ["2026-12-21-3 notes", "[203, 0, 114, 1]", "v10-1-2-3-4", "IpAddr::from([203, 0, 113, 1])"] {
        assert!(public_ipv4_literals(line).is_empty(), "{line}");
    }
}

#[test]
fn finds_a_public_ipv6_address_and_nothing_that_only_looks_like_one() {
    // Hetzner's block, past what the older tests use; put together here so the source holds none.
    let bad = format!("2a01:4f8:{}::1", "c0de");
    for line in [format!("AAAA {bad}"), format!("ssh root@{bad}"), format!("http://[{bad}]:4700/")] {
        assert_eq!(public_ipv6_literals(&line), [bad.as_str()], "{line}");
    }
    for line in
        ["2001:db8::1", "::1", "fd00::1", "fe80::1", "at 12:34:56", "std::fs::read", "2606:4700::1", "a::b"]
    {
        assert!(public_ipv6_literals(line).is_empty(), "{line}");
    }
}

/// A digest of a domain is as good as its name to whoever hashes the registered ones, so none is added.
#[test]
fn a_name_to_hide_goes_in_the_file_git_ignores_and_never_in_the_table() {
    assert_eq!(BANNED_DOMAIN_HASHES.len(), 6, "a new name goes in .weft-private-names, never here");
    let ignored = std::fs::read_to_string(crate::own_tree::file(".gitignore")).unwrap();
    assert!(ignored.lines().any(|line| line == "/.weft-private-names"), "git would commit the list");
    let list = banned("# customers\nTenant-Example.test\n\n");
    assert_eq!(list.len(), 7);
    assert_eq!(scan_file("docs/x.md", "see app.tenant-example.test", &none(), &list).len(), 1);
}

#[test]
fn skips_leading_zero_oid_and_version_noise() {
    assert!(public_ipv4_literals("wse1.team_a.srv_1.5.00.00").is_empty());
    assert!(public_ipv4_literals("oid 1.2.840.113549").is_empty());
}

#[test]
fn synthetic_banned_domain_matches_and_example_passes() {
    let banned = synthetic_banned();
    assert_eq!(
        banned_hostnames("sub.tenant-example.test failed ACME", &banned),
        vec!["sub.tenant-example.test".to_owned()]
    );
    assert_eq!(
        banned_hostnames("Tenant-Example.TEST without HTTPS", &banned),
        vec!["tenant-example.test".to_owned()]
    );
    assert_eq!(
        banned_hostnames("ends with Tenant-Example.TEST.", &banned),
        vec!["tenant-example.test".to_owned()],
        "sentence-ending / FQDN trailing dot"
    );
    assert!(banned_hostnames("shop.example.com and api.example.org", &banned).is_empty());
    assert!(banned_hostnames(r#"promo code "TENANT-EXAMPLE""#, &banned).is_empty());
    assert!(banned_hostnames("tenant-example.testcast.net", &banned).is_empty());
}

#[test]
fn shape_flags_docs_and_tests_with_synthetic_fixtures() {
    let root = temp_dir("flag");
    let bad_doc = "docs/decisions/x.md";
    let bad_test = "crates/domain/src/x_tests.rs";
    let good_doc = "docs/guide.md";
    let bad_ip = dotted(203, 0, 114, 1);
    let other_ip = dotted(198, 51, 102, 1);
    for (file, body) in [
        (bad_doc, format!("live at {bad_ip} and sub.tenant-example.test\n")),
        (bad_test, format!("let _ = \"{other_ip}\";\n")),
        (good_doc, "use 203.0.113.10 and shop.example.com\n".to_owned()),
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
    }
    let files = [bad_doc, bad_test, good_doc].map(str::to_owned);
    // Production shape uses production hashes; synthetic domain won't match those. Check IPv4 via shape,
    // and domain matching via scan_file with the synthetic set.
    let found = shape(&root, &files, &none());
    assert!(found.iter().any(|p| p.contains(&bad_ip)), "{found:?}");
    assert!(found.iter().any(|p| p.contains(&other_ip)), "{found:?}");
    assert!(!found.iter().any(|p| p.contains("203.0.113.10")), "{found:?}");

    let doc_text = std::fs::read_to_string(root.join(bad_doc)).unwrap();
    let domain_hits = scan_file(bad_doc, &doc_text, &none(), &synthetic_banned());
    assert!(domain_hits.iter().any(|p| p.contains("sub.tenant-example.test")), "{domain_hits:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn production_sources_are_scanned_only_in_cfg_test() {
    let bad = dotted(203, 0, 114, 1);
    let prod = format!("fn prod() {{ let _ = \"{bad}\"; }}");
    let src = format!("{prod}\n#[cfg(test)]\nmod t {{ let _ = \"{bad}\"; }}");
    assert_eq!(docs_and_tests("bins/router/src/x.rs", &src, &none()), src.replace(&prod, ""));
    assert_eq!(docs_and_tests("bins/router/src/x.rs", "fn only_prod() {}\n", &none()), "");

    let root = temp_dir("cfg");
    let file = "bins/router/src/tls.rs";
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    // Public IP only in production code (before cfg(test)); allowlisted IP in the test module.
    std::fs::write(
        &path,
        format!(
            "fn prod() {{ let _ = \"{bad}\"; }}\n#[cfg(test)]\nmod t {{\n    #[test]\n    fn a() {{ let _ = \"1.1.1.1\"; }}\n}}\n"
        ),
    )
    .unwrap();
    assert!(shape(&root, &[file.to_owned()], &none()).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn what_ships_below_a_test_item_is_not_scanned_and_all_of_the_test_is() {
    let bad = dotted(203, 0, 114, 1);
    // The braces in the string close nothing, and a comment in a test is as public as its code.
    let text = format!(
        "#[cfg(test)]\r\nmod t {{\r\n    const JSON: &str = r#\"{{\r\n}}\r\n\"#;\r\n    // {bad}\r\n}}\r\n\
         fn ships() {{ let _ = \"{bad}\"; }}\r\n#[cfg(test)]\r\nmod late; // {bad}\r\nconst SHIPS: &str = \"{bad}\";\r\n"
    );
    let file = "bins/router/src/below.rs";
    let found = scan_file(file, &text, &none(), &[]);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with(&format!("{file}:6: ")), "{found:?}");
    assert!(found[1].starts_with(&format!("{file}:10: ")), "{found:?}");
}

#[test]
fn cfg_test_line_numbers_survive_crlf_and_utf8() {
    let bad = dotted(203, 0, 114, 1);
    // CRLF + non-ASCII before the test module; the refused IP is on file line 4 (1-based).
    let text =
        format!("fn prod() {{ /* café */ }}\r\n#[cfg(test)]\r\nmod t {{\r\n    let _ = \"{bad}\";\r\n}}\r\n");
    let file = "bins/router/src/utf.rs";
    let found = scan_file(file, &text, &none(), &[]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with(&format!("{file}:4:")), "{found:?}");
    assert!(found[0].contains(&bad), "{found:?}");
}

#[test]
fn repo_docs_and_tests_pass_including_this_file() {
    let root = crate::own_tree::whole();
    let files = crate::scan::repo_files(root).expect("git ls-files");
    assert!(
        files.iter().any(|f| f == "xtask/src/public_leaks_tests.rs"),
        "test file must be tracked and scanned"
    );
    assert!(files.iter().any(|f| f == "CHANGELOG.md"), "CHANGELOG.md must be scanned as a full file");
    assert_eq!(shape(root, &files, &TestFiles::of(root, &files).unwrap()), Vec::<String>::new());
}

#[test]
fn expanded_paths_are_full_file_scans() {
    assert_eq!(docs_and_tests("CHANGELOG.md", "x\n", &none()), "x\n");
    assert_eq!(docs_and_tests("crates/features/src/lib.rs", "fn a() {}\n", &none()), "fn a() {}\n");
    assert_eq!(docs_and_tests("crates/testkit/src/lib.rs", "fn a() {}\n", &none()), "fn a() {}\n");
    assert_eq!(docs_and_tests("tools/e2e/up.sh", "echo\n", &none()), "echo\n");
    assert_eq!(docs_and_tests("crates/adapters/cloud/src/tests.rs", "fn a() {}\n", &none()), "fn a() {}\n");
    assert_eq!(
        docs_and_tests("crates/adapters/cloud/src/tests_sizes.rs", "fn a() {}\n", &none()),
        "fn a() {}\n"
    );
    assert_eq!(docs_and_tests("crates/adapters/s3/src/stand_in.rs", "fn a() {}\n", &none()), "fn a() {}\n");
    assert_eq!(
        docs_and_tests("crates/adapters/cloud/src/leftovers.rs", "fn a() {}\n", &none()),
        "fn a() {}\n"
    );
    assert_eq!(docs_and_tests("web/sdk/src/client.test.ts", "x\n", &none()), "x\n");
    assert_eq!(docs_and_tests("web/app-sdk/test/client.test.mjs", "x\n", &none()), "x\n");
    for file in
        ["README.md", "CLAUDE.md", ".github/workflows/ci.yml", "install/agent.sh", "web/site/src/a.astro"]
    {
        assert_eq!(docs_and_tests(file, "x\n", &none()), "x\n", "{file}");
    }
    // Of production bins/crates only the test items.
    assert_eq!(
        docs_and_tests("bins/router/src/tls.rs", "fn a() {}\n#[cfg(test)]\n", &none()),
        "\n#[cfg(test)]"
    );
}

/// `fixtures.rs` holds nothing but what tests are given, and not a line of it was read.
#[test]
fn reads_all_of_a_file_that_only_tests_build_whatever_it_is_called() {
    let bad = dotted(203, 0, 114, 1);
    let text = format!("pub(crate) fn server() -> &'static str {{\n    \"{bad}\"\n}}\n");
    let root = temp_dir("alone");
    for file in ["bins/control-plane/src/fixtures.rs", "xtask/src/changelog_repo.rs"] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), &text).unwrap();
        let found = shape(&root, &[file.to_owned()], &TestFiles::these(&[file]));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(&format!("{file}:2: public IPv4 `{bad}`")), "{found:?}");
        assert_eq!(
            shape(&root, &[file.to_owned()], &none()),
            Vec::<String>::new(),
            "{file}, were it to ship"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}
