use super::{bare_hosts, problems_in, shape};
use crate::temp_folder::TempFolder;

/// The `--resolve` line #1573 replaced in flow 90, as it stood before the fix.
const OLD_RESOLVE: &str = "curl --noproxy '*' --cacert $WEFT_E2E/ca/ca.pem --resolve main--shop.preview.weft.localhost:8443:127.0.0.1 \\";

#[test]
fn flags_each_form_a_network_command_takes_a_bare_host() {
    for line in [
        OLD_RESOLVE,
        "curl -sk --connect-to shop6.weft.localhost:443:127.0.0.1:8443 https://shop6.weft.localhost/slow",
        "openssl s_client -connect 127.0.0.1:8443 -servername main--shop.preview.weft.localhost </dev/null",
        "tools/e2e/cert.sh shop6.weft.localhost",
        "dig +short @127.0.0.1 -p 5355 shop.weft.localhost",
        r#"dns '{"name":"www.shop.example.com","cname":"shop.weft.localhost"}'"#,
        "curl -H 'Host: shop.weft.localhost' http://127.0.0.1:8080/",
        r#"curl -H "Host: feature-login--shop.preview.weft.localhost" http://127.0.0.1:8080/"#,
        "node tools/e2e/ws.mjs shop.weft.localhost /live ping",
        "https://hot.weft.localhost:8443/burn",
        "python3 tools/load.py shop.weft.localhost",
        "echo $# ; curl shop.weft.localhost",
        "echo ${#x}; curl shop.weft.localhost",
        "echo a#b; curl shop.weft.localhost",
        // A trailing eight letters is a project name, not a scope (`shop-checkout`, `my-frontend`).
        "curl https://shop-checkout.weft.localhost/",
        "curl https://my-frontend.weft.localhost/",
        "curl https://shop-database.weft.localhost/",
        "curl https://main--shop-checkout.preview.weft.localhost/",
        "curl https://main--shop-database.preview.weft.localhost/",
        // A literal scoped address is refused too; mark it if intentional.
        "curl --resolve shop-1757ems0.weft.localhost:8443:127.0.0.1 https://shop-1757ems0.weft.localhost/",
    ] {
        assert!(!bare_hosts(line).is_empty(), "should flag: {line}");
    }
}

#[test]
fn passes_host_r_wildcards_comments_markers_and_platform_hosts() {
    for line in [
        "H=$(host main--shop.preview.weft.localhost)",
        "curl --resolve $H:8443:127.0.0.1 https://$H:8443/",
        "curl -H \"Host: $(host shop.weft.localhost)\" http://127.0.0.1:8080/",
        "r shop.weft.localhost /cart",
        "r feature-login--shop.preview.weft.localhost /",
        "host shop.weft.localhost",
        r#"r "$name.weft.localhost" /"#,
        r#"H=$(host "$n.weft.localhost")"#,
        "H=$(host $branch--shop.preview.weft.localhost)",
        "curl https://$(host shop-checkout.weft.localhost)/",
        "curl https://$(host ${X:-shop.weft.localhost})/",
        r#"r "${X:-main--shop.preview.weft.localhost}" /"#,
        "# a certificate for hot.weft.localhost from the stack's authority",
        "curl --resolve $H:8443:127.0.0.1 https://$H:8443/burn  # was hot.weft.localhost",
        "MAP *.preview.weft.localhost 127.0.0.1:8443",
        "curl --resolve shop-1757ems0.weft.localhost:8443:127.0.0.1 https://shop-1757ems0.weft.localhost/  # weft-bare-host: literal scoped address",
        "curl -H \"Host: feature--shop-a1b2c3d4.preview.weft.localhost\" http://127.0.0.1:8080/  # weft-bare-host: literal scoped address",
        "curl -H 'Host: shop.weft.localhost' http://127.0.0.1/  # weft-bare-host: own control plane",
        "curl http://app.weft.localhost/",
        "curl http://www.weft.localhost/",
    ] {
        assert_eq!(bare_hosts(line), Vec::<String>::new(), "should pass: {line}");
    }
}

#[test]
fn flags_the_host_a_variable_falls_back_to() {
    for (line, host) in [
        ("curl https://${X:-shop.weft.localhost}/", "shop.weft.localhost"),
        ("curl https://${X:-main--shop.preview.weft.localhost}/", "main--shop.preview.weft.localhost"),
    ] {
        assert_eq!(bare_hosts(line), [host], "{line}");
    }
}

#[test]
fn names_the_variable_in_a_host_it_refuses() {
    for (line, host) in [
        ("curl https://$n.weft.localhost/", "$n.weft.localhost"),
        ("curl https://$b--shop.preview.weft.localhost/", "$b--shop.preview.weft.localhost"),
    ] {
        assert_eq!(bare_hosts(line), [host], "{line}");
    }
}

/// A backslash quotes the next character, but none does inside single quotes.
#[test]
fn reads_quotes_as_a_shell_does() {
    for line in [r"echo 'a\' '#' ; curl shop.weft.localhost", r"echo it\'s ; curl shop.weft.localhost # it's"]
    {
        assert_eq!(bare_hosts(line), ["shop.weft.localhost"], "{line}");
    }
    for line in [r"echo 'a\' # shop.weft.localhost", r"echo it\'s # shop.weft.localhost"] {
        assert_eq!(bare_hosts(line), Vec::<String>::new(), "{line}");
    }
}

#[test]
fn allows_the_made_up_evil_preview_host() {
    let md = "```sh\ntools/e2e/cert.sh $H && tools/e2e/cert.sh evil.preview.weft.localhost\n```\n";
    assert_eq!(problems_in("docs/e2e/162-wefts-cookies-kept-to-their-hosts.md", md), Vec::<String>::new());
}

#[test]
fn regression_flow_90_resolve_before_1573_is_refused() {
    let md =
        format!("# 90\n\n```sh\n{OLD_RESOLVE}\n  https://main--shop.preview.weft.localhost:8443/\n```\n");
    let found = problems_in("docs/e2e/90-certificates-over-acme.md", &md);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found[0].contains("main--shop.preview.weft.localhost")
            && found[0].contains("$(host main--shop.preview.weft.localhost)")
            && found[0].contains("# weft-bare-host: <why>"),
        "{found:?}"
    );
}

#[test]
fn fixed_flow_90_shape_passes() {
    let md = "```sh\nH=$(host main--shop.preview.weft.localhost)\ncurl --resolve $H:8443:127.0.0.1 https://$H:8443/\n```\n";
    assert_eq!(problems_in("docs/e2e/90-certificates-over-acme.md", md), Vec::<String>::new());
}

#[test]
fn names_file_and_line_and_skips_prose_outside_fences() {
    let md = "\
# note

curl -H 'Host: shop.weft.localhost' http://127.0.0.1:8080/

```sh
curl -H 'Host: shop.weft.localhost' http://127.0.0.1:8080/
```
";
    let found = problems_in("docs/e2e/x.md", md);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("docs/e2e/x.md:6: "), "{found:?}");
}

#[test]
fn shape_reads_flows_and_honours_line_markers() {
    let root = TempFolder::new("e2e-hosts");
    std::fs::create_dir_all(root.join("docs/e2e")).unwrap();
    std::fs::write(
        root.join("docs/e2e/90-certificates-over-acme.md"),
        format!("```sh\n{OLD_RESOLVE}\n```\n"),
    )
    .unwrap();
    std::fs::write(
        root.join("docs/e2e/71-a-one-off-command.md"),
        "```sh\ncurl -H 'Host: notes.weft.localhost' http://127.0.0.1:8090/  # weft-bare-host: own control plane\n```\n",
    )
    .unwrap();
    std::fs::write(
        root.join("docs/e2e/162-wefts-cookies-kept-to-their-hosts.md"),
        "```sh\ntools/e2e/cert.sh evil.preview.weft.localhost\n```\n",
    )
    .unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("90-certificates-over-acme.md"), "{found:?}");
    assert!(found[0].contains("main--shop.preview.weft.localhost"), "{found:?}");
}

#[test]
fn repo_flows_pass_the_check() {
    // Looks at every flow, as `cargo xtask check` does for any change.
    let root = crate::own_tree::whole();
    assert_eq!(shape(root), Vec::<String>::new(), "{:?}", shape(root));
}
