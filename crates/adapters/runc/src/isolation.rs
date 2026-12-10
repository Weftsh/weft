//! Which network each container joins (decision 0166): one made for it alone (`network::connect`), whatever it runs.
//! An app's has its `PORT` forwarded in from the server's loopback, which is how the router reaches it; a build's,
//! a one-off command's and a worker's have nothing forwarded in. Out of it, a container reaches the internet, the
//! server's own address as anyone does, and on the server's loopback only the proxy the agent's settings name there
//! (and, for a preview's screenshot, the router's port): never another app, the router's other ports, the agent, or
//! whatever else the server keeps on its loopback.
//!
//! The network has an address of its own, never the server's: pasta would otherwise copy the server's into it, and a
//! connection to the server's own address (an app asking for its own public URL, which DNS points at its server)
//! would stay inside, where nothing listens.

use std::net::IpAddr;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use weft_domain::APP_PORTS;
use weft_ports::ProcessSpec;

use crate::runtime::RuncRuntime;

/// Where a container's DNS queries go, and its gateway: pasta answers there with the server's own resolver.
pub(crate) const DNS: &str = "169.254.1.1";

/// The container's own addresses in its network: link-local and a unique local one, which no server has.
pub(crate) const ADDRESSES: [&str; 2] = ["169.254.1.2", "fd77:6566:7400::2"];

/// The size of the IPv4 network those are in, which `DNS` is in too.
pub(crate) const NETMASK: &str = "16";

/// The file in a container's bundle shown to it as `/etc/resolv.conf`.
pub(crate) const RESOLVER: &str = "resolv.conf";

/// The settings that name a proxy the agent passes on (`host::PASSED`): one on the server's loopback is reached
/// through the container's own.
const PROXIES: [&str; 4] = ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"];

/// The port an app calls another of its team's on, as `http://<project>.internal` (decision 0167): its own loopback's,
/// which pasta forwards to the app's caller port on the server's, where the router takes the call as this app's.
pub(crate) const CALLED_ON: u16 = 80;

/// What pasta forwards between a container's network and the server's loopback.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Forwards {
    /// The port pasta listens on on the server's loopback, and the one inside it forwards to.
    pub(crate) inward: Option<(u16, u16)>,
    /// Ports on the server's loopback the container reaches at the same port on its own.
    pub(crate) outward: Vec<u16>,
    /// The app's caller port on the server's loopback, which its own `CALLED_ON` is forwarded to.
    pub(crate) caller: Option<u16>,
}

impl Forwards {
    /// pasta's `--tcp-ports`.
    pub(crate) fn inward(&self) -> String {
        self.inward.map_or_else(|| "none".to_owned(), |(port, inside)| format!("127.0.0.1/{port}:{inside}"))
    }

    /// pasta's `--tcp-ns`.
    pub(crate) fn outward(&self) -> String {
        let same = self.outward.iter().map(u16::to_string);
        let called = self.caller.map(|port| format!("{CALLED_ON}:{port}"));
        let all: Vec<String> = same.chain(called).collect();
        if all.is_empty() { "none".to_owned() } else { all.join(",") }
    }
}

/// A network made for a container, which it joins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Joined {
    /// The process that holds the network as long as the container runs (`network::connect`).
    pub(crate) holder: u32,
    /// How the container joins it.
    pub(crate) joins: Joins,
    /// The file it is shown as `/etc/resolv.conf` (`resolver`).
    pub(crate) resolver: PathBuf,
}

/// How a container joins the namespaces pasta made for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Joins {
    /// The network alone, named in its `config.json`, as the user it runs as on the server: a container the agent
    /// makes as root, which CRIU can snapshot.
    Network,
    /// The network and pasta's user namespace, both named in its `config.json`, from which runc reads the user map:
    /// an image app's (whose root inside is the app's user on the server), and runc's for an agent that is not root.
    WithUser,
    /// Both, by being started in them (`entering`): runsc's for an agent that is not root, which cannot open pasta's
    /// user namespace from the one it would make of its own ("permission denied") and is not handed one in a
    /// config. Its `config.json` names neither, so the container shares the namespaces runsc starts in.
    StartedInside,
}

/// The settings that say where a proxy is not used.
const NOT_PROXIED: [&str; 2] = ["NO_PROXY", "no_proxy"];

/// The names an app calls its team's others by (decision 0167), as a proxy setting names them.
const INTERNAL: &str = ".internal";

/// `passed`, the agent's settings, with `INTERNAL` among the names no proxy is used for, wherever they name a proxy: an
/// app's call to another of its team's goes to its own loopback, never to a proxy, which could not reach it.
pub(crate) fn not_proxying_calls(passed: &[(String, String)]) -> Vec<(String, String)> {
    let proxied = passed.iter().any(|(name, _)| PROXIES.contains(&name.as_str()));
    let mut settings: Vec<(String, String)> = passed
        .iter()
        .map(|(name, value)| match NOT_PROXIED.contains(&name.as_str()) {
            true if !value.split(',').any(|entry| entry.trim() == INTERNAL) => {
                let joined =
                    if value.trim().is_empty() { INTERNAL.to_owned() } else { format!("{value},{INTERNAL}") };
                (name.clone(), joined)
            }
            _ => (name.clone(), value.clone()),
        })
        .collect();
    for name in NOT_PROXIED {
        if proxied && !passed.iter().any(|(given, _)| given == name) {
            settings.push((name.to_owned(), INTERNAL.to_owned()));
        }
    }
    settings
}

/// The ports on the server's loopback a container may reach: the proxies `passed` names there, then `reach`; never
/// a port an app may be given.
pub(crate) fn outward(passed: &[(String, String)], reach: &[u16]) -> Vec<u16> {
    let proxies = passed
        .iter()
        .filter(|(name, _)| PROXIES.contains(&name.as_str()))
        .filter_map(|(_, url)| on_loopback(url));
    let (low, high) = APP_PORTS;
    let mut ports: Vec<u16> = proxies
        .chain(reach.iter().copied())
        .filter(|port| *port != 0 && !(low..=high).contains(port))
        .collect();
    ports.sort_unstable();
    ports.dedup();
    ports
}

/// The port of a proxy's URL whose host is the server's loopback: the one it names, or its scheme's (`http` when it
/// names none); nothing for a proxy anywhere else.
pub(crate) fn on_loopback(url: &str) -> Option<u16> {
    let (scheme, rest) = url.trim().split_once("://").map_or(("http", url.trim()), |(s, r)| (s, r));
    let authority = rest.split(['/', '?', '#']).next()?;
    let address = authority.rsplit_once('@').map_or(authority, |(_, address)| address);
    let (host, port) = match address.strip_prefix('[') {
        Some(v6) => {
            let (host, after) = v6.split_once(']')?;
            (host, after.strip_prefix(':'))
        }
        None => address.rsplit_once(':').map_or((address, None), |(host, port)| (host, Some(port))),
    };
    let loopback =
        host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    if !loopback {
        return None;
    }
    match port {
        Some(port) => port.parse().ok(),
        None if scheme.eq_ignore_ascii_case("https") => Some(443),
        None => Some(80),
    }
}

/// What a container's `/etc/resolv.conf` says, from the server's: its queries go to `DNS`, where pasta answers with
/// the server's resolver, which a container cannot reach (`127.0.0.53`, systemd-resolved's, is the server's loopback);
/// the server's search domains and options stay.
pub(crate) fn resolver(server: &str) -> String {
    let kept = server.lines().filter(|line| {
        let word = line.split_whitespace().next().unwrap_or_default();
        matches!(word, "search" | "domain" | "options")
    });
    let mut text = format!("nameserver {DNS}\n");
    for line in kept {
        text.push_str(line.trim());
        text.push('\n');
    }
    text
}

/// Writes `resolver` into `bundle`, readable by whoever the container runs as, whatever the agent's umask.
fn write_resolver(bundle: &Path) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let server = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    let path = bundle.join(RESOLVER);
    std::fs::write(&path, resolver(&server))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    Ok(path)
}

/// Joins `joined` in a container's `linux` section: its network, and pasta's user namespace where it joins that too
/// (whose user map runc then reads from it); or neither, for a container started inside them, which shares both.
pub(crate) fn join(linux: &mut Map<String, Value>, joined: &Joined) {
    let mut namespaces: Vec<Value> =
        linux.get("namespaces").and_then(Value::as_array).cloned().unwrap_or_default();
    let replaced: &[&str] = if joined.joins == Joins::Network { &["network"] } else { &["user", "network"] };
    namespaces
        .retain(|ns| !ns.get("type").and_then(Value::as_str).is_some_and(|kind| replaced.contains(&kind)));
    if joined.joins != Joins::Network {
        linux.remove("uidMappings");
        linux.remove("gidMappings");
    }
    if joined.joins != Joins::StartedInside {
        if joined.joins == Joins::WithUser {
            namespaces.push(json!({"type": "user", "path": format!("/proc/{}/ns/user", joined.holder)}));
        }
        namespaces.push(json!({"type": "network", "path": format!("/proc/{}/ns/net", joined.holder)}));
    }
    linux.insert("namespaces".to_owned(), Value::Array(namespaces));
}

/// What starts a container's engine inside the namespaces it joins by being started in them (`StartedInside`), as
/// the agent's user (whose credentials are kept: pasta's namespace refuses `setgroups`, and maps that user to its
/// root): nothing for any other container.
pub(crate) fn entering(joined: Option<&Joined>) -> Vec<String> {
    match joined {
        Some(joined) if joined.joins == Joins::StartedInside => {
            let target = joined.holder.to_string();
            ["nsenter", "--target", &target, "--user", "--net", "--preserve-credentials", "--"]
                .map(str::to_owned)
                .to_vec()
        }
        _ => Vec::new(),
    }
}

/// Makes the network a container joins, in `bundle`, owned by `user` on the server: its resolver, then pasta.
/// `root`: whether the agent is; `gvisor`: whether runsc makes the container.
pub(crate) fn connect(
    bundle: &Path,
    user: (u32, u32),
    (root, gvisor): (bool, bool),
    forwards: &Forwards,
) -> Result<Joined, String> {
    let resolver = write_resolver(bundle).map_err(|e| format!("cannot write its resolver: {e}"))?;
    let holder = crate::network::connect(bundle, user, root, forwards)?;
    let joins = match (root, gvisor) {
        (true, _) => Joins::Network,
        (false, false) => Joins::WithUser,
        (false, true) => Joins::StartedInside,
    };
    Ok(Joined { holder, joins, resolver })
}

/// The network an app's container joins: its `PORT` forwarded in (an image app's to the port its image listens on),
/// a proxy on the server's loopback forwarded out (never for an image app, which is given none of the agent's
/// settings), and its calls to its team's other apps (`caller`).
pub(crate) fn for_app(runtime: &RuncRuntime, spec: &ProcessSpec) -> Result<Joined, String> {
    let bundle = runtime.bundle(&spec.id);
    let user = crate::image::on_server(&runtime.host, runtime.user_for(spec));
    let caller = caller(spec);
    if spec.calls.is_some() && caller.is_none() {
        let said = format!(
            "weft: its image listens on port {CALLED_ON}, where calls to the team's other apps go: it calls none of them by name\n"
        );
        let log = std::fs::OpenOptions::new().append(true).open(runtime.log(&spec.id));
        drop(log.and_then(|mut log| std::io::Write::write_all(&mut log, said.as_bytes())));
    }
    let forwards = match &spec.image {
        Some(image) => {
            Forwards { inward: Some((image.port, image.config.port())), outward: Vec::new(), caller }
        }
        None => Forwards {
            inward: port(spec).map(|port| (port, port)),
            outward: outward(&runtime.passed, &[]),
            caller,
        },
    };
    let joined = connect(&bundle, user, (runtime.host.root, runtime.oci.engine.gvisor()), &forwards)?;
    let image = spec.image.is_some() && joined.joins == Joins::Network;
    Ok(Joined { joins: if image { Joins::WithUser } else { joined.joins }, ..joined })
}

/// The caller port `spec`'s calls are forwarded to (decision 0167): none where it has none, or where its image listens
/// on `CALLED_ON` itself, which pasta cannot take too; that app calls no other by name, and says so in its output.
pub(crate) fn caller(spec: &ProcessSpec) -> Option<u16> {
    let calls = spec.calls.as_ref()?;
    if spec.image.as_ref().is_some_and(|image| image.config.port() == CALLED_ON) {
        return None;
    }
    Some(calls.port)
}

/// The port an app's process is to listen on: its `PORT`; none for a worker.
fn port(spec: &ProcessSpec) -> Option<u16> {
    spec.env.iter().find(|(name, _)| name == "PORT").and_then(|(_, value)| value.parse().ok())
}

#[cfg(test)]
#[path = "isolation_tests.rs"]
mod tests;
