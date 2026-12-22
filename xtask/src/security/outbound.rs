//! What the control plane connects to is held to one judge (decision 0111). An address a team names may lead into the
//! network the control plane stands in, so an adapter that takes one judges it after its name is resolved and connects
//! to the address it judged. Whether an adapter takes one cannot be read from its code, so each adapter with a network
//! client says here who names its hosts, and one that says nothing, or says a team does and holds no guard, fails. The
//! router stands where every app's own port answers it, so what a deploy names is asked through that adapter too
//! (decision 0154), and the files of its own that open connections are listed here.

use super::Code;

/// Who names the hosts an adapter connects to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// The vendor, or a setting of the operator's: one fixed host, reached by a path.
    ByUs,
    /// Someone the operator does not know: the adapter holds this text, its guard on the resolved address.
    ByATeam { guard: &'static str },
}

const ADAPTERS: [(&str, Named); 16] = [
    ("acme", Named::ByUs),
    ("cloud", Named::ByUs),
    ("cloudflare", Named::ByUs),
    ("digitalocean-dns", Named::ByUs),
    // The certificate probe's address is chosen by `weft_domain::to_ask`; everything else resolves through this.
    ("fetch", Named::ByATeam { guard: "found.filter(|a| allowed(&trusted, a.ip()))" }),
    ("github", Named::ByUs),
    ("nameserver", Named::ByUs),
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

/// What only code that opens a connection of its own says.
const CLIENTS: [&str; 9] = [
    "ureq::Agent",
    "ureq::get(",
    "ureq::post(",
    "TcpStream::connect",
    "UdpSocket::bind",
    "lookup_host(",
    "HttpConnector",
    "client::connect(",
    "SmtpTransport",
];

/// The router's files that open connections of their own: to the apps on its server, to its team's other routers, and
/// to a resolver. A site a deploy names is asked through the fetch adapter, which judges its address.
const ROUTERS: [&str; 4] = [
    "bins/router/src/opening.rs",
    "bins/router/src/proxy.rs",
    "bins/router/src/serving.rs",
    "bins/router/src/tls_dns.rs",
];

/// Adapters made for a host a team names, and what the control plane says where it makes one.
const MADE: [&str; 2] = ["SshShell::default()", "S3Store::new("];
const HELD: &str = ".only_to(weft_domain::is_public)";
/// How a test makes a client that may reach this machine (`HttpWebhooks`, `HttpImages`, `HttpProbe`): no program does.
const TRUSTING: &str = "::trusting(";

pub(super) fn shape(code: &[Code]) -> Vec<String> {
    judge(code, &ADAPTERS)
}

fn judge(code: &[Code], known: &[(&str, Named)]) -> Vec<String> {
    let client = |text: &str| CLIENTS.into_iter().find(|client| text.contains(client));
    let mut problems = Vec::new();
    for (file, text) in code {
        if let Some(adapter) = file.strip_prefix("crates/adapters/").and_then(|rest| rest.split('/').next()) {
            if let Some(client) = client(text)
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
        } else if file.starts_with("bins/router/src/") && !ROUTERS.contains(&file.as_str()) {
            if let Some(client) = client(text) {
                problems.push(format!(
                    "{file}: `{client}` in the router, where a deploy or its variables may name the host: ask another \
                     site through `weft_adapter_fetch::Origins`, which judges its address (decision 0154), or add the \
                     file to ROUTERS in xtask/src/security/outbound.rs where it leads to an app or a router"
                ));
            }
        } else if file.starts_with("bins/control-plane/src/") {
            if let Some(client) = client(text) {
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

#[cfg(test)]
#[path = "outbound_tests.rs"]
mod tests;
