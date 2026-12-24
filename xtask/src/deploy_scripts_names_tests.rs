use super::names::{CADDYFILE, HTTP, HTTPS, problems};
use super::sandbox::repo_root;

fn ours(rel: &str) -> String {
    std::fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The repository's three files, each through a change of its own.
fn said(
    caddyfile: impl Fn(String) -> String,
    https: impl Fn(String) -> String,
    http: impl Fn(String) -> String,
) -> Vec<String> {
    problems(&caddyfile(ours(CADDYFILE)), &https(ours(HTTPS)), &http(ours(HTTP)))
}

fn same(text: String) -> String {
    text
}

/// A change that has to find what it changes, so that no test passes for a file that was written another way.
fn swap(from: &'static str, to: &'static str) -> impl Fn(String) -> String {
    move |text| {
        assert!(text.contains(from), "no {from:?} in {text}");
        text.replacen(from, to, 1)
    }
}

fn add(more: &'static str) -> impl Fn(String) -> String {
    move |text| text + more
}

/// Each refusal, in order, holds the words it is given.
fn refused(found: &[String], wanted: &[&[&str]]) {
    let held = found.len() == wanted.len()
        && found.iter().zip(wanted).all(|(said, words)| words.iter().all(|word| said.contains(word)));
    assert!(held, "wanted {wanted:#?}, got {found:#?}");
}

const HTTPS_STATUS: &str = "\nhttps://status.weft.sh {\n\tbind 127.0.0.1\n\trespond \"up\"\n}\n";
const HTTP_STATUS: &str = "\nhttp://status.weft.sh {\n\tbind 127.0.0.1\n\tredir https://{host}{uri} 308\n}\n";

#[test]
fn the_front_doors_names_are_the_caddyfiles() {
    assert_eq!(said(same, same, same), Vec::<String>::new());
}

/// What passed every gate and could not be reached: a site added to the Caddyfile alone.
#[test]
fn a_site_added_to_the_caddyfile_alone_is_refused_with_the_lines_to_add() {
    refused(
        &said(add(HTTPS_STATUS), same, same),
        &[
            &[HTTPS, "add the line `status.weft.sh 127.0.0.1:4443;`"],
            &[HTTP, "`server_name weft.sh app.weft.sh mcp.weft.sh status.weft.sh;`"],
            &[CADDYFILE, "`http://status.weft.sh`", "`redir https://{host}{uri} 308`"],
        ],
    );
    let everywhere = said(
        move |text| text + HTTPS_STATUS + HTTP_STATUS,
        add("status.weft.sh 127.0.0.1:4443;\n"),
        swap("mcp.weft.sh;", "mcp.weft.sh status.weft.sh;"),
    );
    assert_eq!(everywhere, Vec::<String>::new());
}

#[test]
fn a_name_missing_from_one_file_is_refused_for_that_file() {
    refused(
        &said(same, swap("mcp.weft.sh 127.0.0.1:4443;\n", ""), same),
        &[&[HTTPS, "`mcp.weft.sh 127.0.0.1:4443;`"]],
    );
    refused(&said(same, same, swap(" mcp.weft.sh;", ";")), &[&[HTTP, "`mcp.weft.sh`"]]);
}

#[test]
fn a_name_with_no_https_site_is_refused_where_it_stands() {
    refused(
        &said(
            same,
            add("old.weft.sh 127.0.0.1:4443;\n"),
            swap("server_name weft.sh", "server_name old.weft.sh weft.sh"),
        ),
        &[
            &["https-names.map:7:", "take out `old.weft.sh`", "certificate"],
            &["http-names.conf:4:", "take out `old.weft.sh`", "certificate"],
        ],
    );
}

#[test]
fn a_name_port_80_does_not_send_on_to_https_is_refused() {
    let one: &[&[&str]] = &[&[CADDYFILE, "`http://mcp.weft.sh`"]];
    refused(&said(swap(", http://mcp.weft.sh {", " {"), same, same), one);
    // A site that is there and sends nobody on, or only some.
    for sends in [
        "respond \"hello\"",
        "redir https://app.weft.sh{uri} 308",
        "redir /old/* https://{host}{uri} 308",
        "handle /old {\n\t\tredir https://{host}{uri} 308\n\t}",
    ] {
        let caddyfile = swap(", http://mcp.weft.sh {", " {")(ours(CADDYFILE));
        let caddyfile = format!("{caddyfile}\nhttp://mcp.weft.sh {{\n\t{sends}\n}}\n");
        refused(&problems(&caddyfile, &ours(HTTPS), &ours(HTTP)), one);
    }
}

#[test]
fn a_name_sent_anywhere_but_to_caddy_is_refused() {
    for to in ["127.0.0.1:4080", "127.0.0.1:443", "192.0.2.1:4443", "localhost:4443", "caddy"] {
        let https = ours(HTTPS).replacen("app.weft.sh 127.0.0.1:4443;", &format!("app.weft.sh {to};"), 1);
        refused(
            &problems(&ours(CADDYFILE), &https, &ours(HTTP)),
            &[&["https-names.map:5:", "`app.weft.sh 127.0.0.1:4443;`"]],
        );
    }
    // The port is the Caddyfile's own, whichever that is.
    let moved = said(swap("https_port 4443", "https_port 5443"), same, same);
    refused(&moved, &[&["weft.sh 127.0.0.1:5443;"], &["app.weft.sh 127.0.0.1:5443;"], &["mcp.weft.sh"]]);
}

#[test]
fn a_name_that_stands_in_one_file_twice_is_refused() {
    refused(
        &said(
            same,
            add("weft.sh 127.0.0.1:4443;\n"),
            swap("server_name weft.sh", "server_name weft.sh\n\tweft.sh"),
        ),
        &[&["https-names.map:7:", "`weft.sh`", "twice"], &["http-names.conf:5:", "`weft.sh`", "twice"]],
    );
}

#[test]
fn the_map_holds_names_and_nothing_else() {
    for line in [
        "default 127.0.0.1:4443;",
        "include /etc/nginx/more.map;",
        "hostnames;",
        "volatile;",
        "*.weft.sh 127.0.0.1:4443;",
        ".weft.sh 127.0.0.1:4443;",
        "weft.* 127.0.0.1:4443;",
        "~^.+\\.weft\\.sh$ 127.0.0.1:4443;",
        "weft.dev 127.0.0.1:4443;",
        "notweft.sh 127.0.0.1:4443;",
        "a..weft.sh 127.0.0.1:4443;",
        "\"app.weft.sh\" 127.0.0.1:4443;",
        "x.weft.sh 127.0.0.1:4443; y.weft.sh 127.0.0.1:4443;",
        "x.weft.sh 127.0.0.1:4443",
        "x.weft.sh",
        "}",
    ] {
        let https = format!("{}{line}\n", ours(HTTPS));
        refused(
            &problems(&ours(CADDYFILE), &https, &ours(HTTP)),
            &[&["https-names.map:7:", "take out", line]],
        );
    }
}

#[test]
fn the_other_file_holds_one_server_name_and_nothing_else() {
    for extra in [
        "listen 80;",
        "include /etc/nginx/more.conf;",
        "server_name app.weft.sh;",
        "return 301 https://weft.dev;",
        "}",
    ] {
        let http = format!("{}{extra}\n", ours(HTTP));
        let word = extra.split_whitespace().next().unwrap();
        refused(
            &problems(&ours(CADDYFILE), &ours(HTTPS), &http),
            &[&["http-names.conf:5:", "take out", &format!("`{word}`")]],
        );
    }
    for name in ["*.weft.sh", ".weft.sh", "~^.+\\.weft\\.sh$", "_", "\"\"", "default", "weft.dev", "$host"] {
        let http = ours(HTTP).replacen("mcp.weft.sh;", &format!("mcp.weft.sh {name};"), 1);
        refused(
            &problems(&ours(CADDYFILE), &ours(HTTPS), &http),
            &[&["http-names.conf:4:", "take out", &format!("`{name}`")]],
        );
    }
    refused(
        &said(same, same, swap("server_name weft.sh", "listen 80; server_name weft.sh")),
        &[&["http-names.conf:4:", "`listen`", "server_name"]],
    );
    // nginx would read on into whatever the server's own file says next.
    refused(&said(same, same, swap("mcp.weft.sh;", "mcp.weft.sh")), &[&[HTTP, "has to end in `;`"]]);
    refused(&said(same, same, |_| String::new()), &[&[HTTP, "server_name weft.sh app.weft.sh mcp.weft.sh;"]]);
}

#[test]
fn what_a_comment_says_counts_for_nothing() {
    refused(
        &said(same, swap("mcp.weft.sh 127", "# mcp.weft.sh 127"), swap(" mcp.weft.sh;", "; # mcp.weft.sh;")),
        &[&[HTTPS, "`mcp.weft.sh 127.0.0.1:4443;`"], &[HTTP, "`mcp.weft.sh`"]],
    );
    // A site: its name is then in both files without one.
    refused(
        &said(swap("https://mcp.weft.sh {", "# https://mcp.weft.sh {\n(gone) {"), same, same),
        &[&["https-names.map:6:", "`mcp.weft.sh`"], &["http-names.conf:4:", "`mcp.weft.sh`"]],
    );
    // And what sends every name on.
    let sent = said(swap("\tredir https://{host}", "\t# redir https://{host}"), same, same);
    refused(&sent, &[&["`http://weft.sh`"], &["`http://app.weft.sh`"], &["`http://mcp.weft.sh`"]]);
}

/// Caddy serves each of these, with a certificate, or takes sites from a file this check never sees.
#[test]
fn a_site_written_another_way_is_not_passed_over() {
    for address in [
        "status.weft.sh",
        "https://status.weft.sh:4443",
        "https://status.weft.sh/up/*",
        "https://weft.sh:9443,\nhttps://status.weft.sh",
    ] {
        let caddyfile = format!("{}\n{address} {{\n}}\n", ours(CADDYFILE));
        let found = problems(&caddyfile, &ours(HTTPS), &ours(HTTP));
        assert!(found.iter().any(|said| said.contains("`status.weft.sh 127.0.0.1:4443;`")), "{found:?}");
    }
    for line in ["https://*.weft.sh {\n}", "https://weft.dev {\n}", "{$MORE} {\n}", "import sites/*"] {
        let caddyfile = format!("{}\n{line}\n", ours(CADDYFILE));
        let found = problems(&caddyfile, &ours(HTTPS), &ours(HTTP));
        assert!(found.iter().any(|said| said.contains("cannot be passed on")), "{line}: {found:?}");
    }
}
