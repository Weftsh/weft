//! What the control plane connects to is held to one judge (decision 0111). An address a team names may lead into the
//! network the control plane stands in, so an adapter that takes one judges it after its name is resolved and connects
//! to the address it judged. Whether an adapter takes one cannot be read from its code, so each adapter with a network
//! client says here who names its hosts, and one that says nothing, or says a team does and holds no guard, fails. That
//! it has one is read from what its Cargo.toml depends on, however its code spells it.

use std::path::Path;

use super::Code;
use crate::scan::strip_toml_comments;

/// Who names the hosts an adapter connects to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// The vendor, or a setting of the operator's: one fixed host, reached by a path.
    ByUs,
    /// Someone the operator does not know: the adapter holds this text, its guard on the resolved address.
    ByATeam { guard: &'static str },
}

const ADAPTERS: [(&str, Named); 17] = [
    ("acme", Named::ByUs),
    ("cloud", Named::ByUs),
    ("cloudflare", Named::ByUs),
    ("digitalocean-dns", Named::ByUs),
    // The certificate probe's address is chosen by `weft_domain::to_ask`; everything else resolves through this.
    ("fetch", Named::ByATeam { guard: "found.filter(|a| allowed(&trusted, a.ip()))" }),
    ("github", Named::ByUs),
    ("nameserver", Named::ByUs),
    ("postgres", Named::ByUs),
    ("posthog", Named::ByUs),
    ("route53", Named::ByUs),
    ("s3", Named::ByATeam { guard: "if (self.allowed)(address.ip())" }),
    ("smtp", Named::ByUs),
    ("ssh", Named::ByATeam { guard: ".filter(|address| allowed(address.ip()))" }),
    ("stripe", Named::ByUs),
    ("toolchains", Named::ByUs),
    ("vercel", Named::ByUs),
    ("webrisk", Named::ByUs),
];

/// Crates that open connections: an adapter whose program depends on one has a client. So has one that asks for tokio's
/// `net`, or names one of `SOCKETS`, as the workspace gives `net` to every crate that has tokio.
const CLIENT_CRATES: [&str; 8] =
    ["hyper-util", "instant-acme", "lettre", "reqwest", "russh", "sqlx", "ureq", "weft-reach"];

/// How code opens a connection with tokio or the standard library alone. A server's own socket is none of these but
/// `TcpStream`, which it is handed for each caller: the control plane, which serves, is held to `CLIENTS` alone.
const SOCKETS: [&str; 6] =
    ["TcpStream", "TcpSocket", "UdpSocket", "lookup_host", "ToSocketAddrs", "to_socket_addrs"];

/// What only code that opens a connection of its own says.
const CLIENTS: [&str; 11] = [
    "ureq::Agent",
    "ureq::agent(",
    "ureq::get(",
    "ureq::post(",
    "TcpStream::connect",
    "TcpSocket",
    "UdpSocket::bind",
    "lookup_host(",
    "HttpConnector",
    "client::connect(",
    "SmtpTransport",
];

/// Adapters made for a host a team names, and what the control plane says where it makes one.
const MADE: [&str; 2] = ["SshShell::default()", "S3Store::new("];
const HELD: &str = ".only_to(weft_domain::is_public)";
/// How a test makes a client that may reach this machine (`HttpWebhooks`, `HttpImages`, `HttpProbe`): no program does.
const TRUSTING: &str = "::trusting(";
const MANIFEST: &str = "/Cargo.toml";

pub(super) fn shape(root: &Path, files: &[String], code: &[Code]) -> Vec<String> {
    let manifests =
        files.iter().filter(|file| file.starts_with("crates/adapters/") && file.ends_with(MANIFEST));
    let read = |file: &String| Some((file.clone(), std::fs::read_to_string(root.join(file)).ok()?));
    let manifests: Vec<Code> = manifests.filter_map(read).collect();
    judge(&manifests, code, &ADAPTERS)
}

fn judge(manifests: &[Code], code: &[Code], known: &[(&str, Named)]) -> Vec<String> {
    let said = |text: &str, names: &[&'static str]| names.iter().copied().find(|name| text.contains(name));
    let mut problems = Vec::new();
    for (file, text) in manifests.iter().chain(code) {
        if let Some(adapter) = file.strip_prefix("crates/adapters/").and_then(|rest| rest.split('/').next()) {
            let client = if file.ends_with(MANIFEST) {
                depended(text)
            } else {
                said(text, &CLIENTS).or_else(|| said(text, &SOCKETS))
            };
            if let Some(client) = client
                && !known.iter().any(|(name, _)| *name == adapter)
            {
                problems.push(format!(
                    "{file}: `{client}` in an adapter that does not say who names its hosts: add it to ADAPTERS in \
                     xtask/src/security/outbound.rs, and where a team does, judge each resolved address with \
                     weft_domain::is_public and connect to that one (decision 0111)"
                ));
            }
        } else if file.starts_with("bins/") && text.contains(TRUSTING) {
            problems.push(format!(
                "{file}: `{TRUSTING}..` lets a client past the judge of public addresses, for a test: make it with \
                 `::new(` (decision 0111)"
            ));
        } else if file.starts_with("bins/control-plane/src/") {
            if let Some(client) = said(text, &CLIENTS) {
                problems.push(format!(
                    "{file}: `{client}` in the control plane: it reaches out through adapters alone (decision 0111)"
                ));
            }
            if let Some(made) = MADE.into_iter().find(|made| text.contains(made))
                && !text.contains(HELD)
            {
                problems.push(format!(
                    "{file}: `{made}..` takes a host a team names: hold it with `{HELD}` (decision 0111)"
                ));
            }
        }
    }
    for (name, named) in known {
        let Named::ByATeam { guard } = named else { continue };
        let folder = format!("crates/adapters/{name}/");
        if !code.iter().any(|(file, text)| file.starts_with(&folder) && text.contains(guard)) {
            problems.push(format!(
                "{folder}: a team names its hosts and `{guard}`, which judges each address it resolves, is gone \
                 (decision 0111)"
            ));
        }
    }
    problems
}

/// What a manifest's program depends on that opens connections, by the name of its crate.
fn depended(manifest: &str) -> Option<&'static str> {
    let all = dependencies(manifest);
    let is = |of: &str| {
        let renamed = format!("package=\"{of}\"");
        all.iter().any(|(name, said)| name == of || said.contains(&renamed))
    };
    let net = || all.iter().any(|(name, said)| name == "tokio" && said.contains("\"net\""));
    CLIENT_CRATES.into_iter().find(|name| is(name)).or_else(|| net().then_some("tokio's net"))
}

/// Each dependency of a manifest's program, and all that is said of it, without its spaces. What only its tests or its
/// build script have opens no connection for anyone.
fn dependencies(manifest: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    // Whether the lines being read each name a dependency, or all belong to the last one found.
    let (mut lists, mut of_one) = (false, false);
    for line in strip_toml_comments(manifest).lines() {
        let line: String = line.split_whitespace().collect();
        let open = found.last_mut().filter(|(_, said)| said.matches('[').count() > said.matches(']').count());
        if let Some((_, said)) = open {
            said.push_str(&line);
        } else if let Some(table) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            let one =
                table.strip_prefix("dependencies.").or(table.split_once(".dependencies.").map(|(_, of)| of));
            lists = table == "dependencies" || table.ends_with(".dependencies");
            of_one = one.is_some();
            found.extend(one.map(|name| (name.to_owned(), String::new())));
        } else if lists && let Some(name) = line.split(['.', '=']).next().filter(|name| !name.is_empty()) {
            found.push((name.to_owned(), line.clone()));
        } else if of_one && let Some((_, said)) = found.last_mut() {
            said.push_str(&line);
        }
    }
    found
}

#[cfg(test)]
#[path = "outbound_tests.rs"]
mod tests;
