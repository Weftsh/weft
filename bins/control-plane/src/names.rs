//! Weft's names in DNS (decision 0050): the zone brought to where apps run every half minute and as soon as
//! anything changes, on every control plane, with no lock between them (`specs/tla/Names.tla`).

use std::net::SocketAddr;
use std::time::Duration;

use weft_application::{Names, NamesError};
use weft_domain::{OurDomains, ZoneChange};
use weft_ports::Dns;

use crate::state::{AppState, Stores};

/// How often the zone is brought up to date when nothing announces a change: what a server going quiet, which
/// nothing announces, waits for at most.
pub const EVERY: Duration = Duration::from_secs(30);

/// The control plane as a name server for Weft's domains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where it answers, over UDP and TCP (`WEFT_DNS_LISTEN`; port 53 on a server the domains' NS records name).
    pub listen: SocketAddr,
    /// The names its NS records give (`WEFT_DNS_NAMESERVERS`, comma-separated): the host of `WEFT_PUBLIC_URL`
    /// by default. A name inside Weft's own domains is refused: its address would have to live in the zone.
    pub nameservers: Vec<String>,
    /// Whether servers at private addresses get names (`WEFT_DNS_PRIVATE_ADDRESSES=1`: a network of the
    /// operator's own, or a test on one machine). Off, only public addresses are published.
    pub private: bool,
}

impl Settings {
    /// Reads `WEFT_DNS_LISTEN`, `WEFT_DNS_NAMESERVERS` and `WEFT_DNS_PRIVATE_ADDRESSES`: `None` when the control
    /// plane answers no DNS.
    pub fn from_env(get: impl Fn(&str) -> Option<String>, public_url: &str) -> Result<Option<Self>, String> {
        let Some(listen) = get("WEFT_DNS_LISTEN").filter(|l| !l.trim().is_empty()) else { return Ok(None) };
        let listen = listen.trim().parse().map_err(|_| {
            format!("WEFT_DNS_LISTEN is an address and port, like 0.0.0.0:53, not `{listen}`")
        })?;
        let nameservers: Vec<String> = match get("WEFT_DNS_NAMESERVERS") {
            Some(names) if !names.trim().is_empty() => {
                names.split(',').map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned).collect()
            }
            _ => vec![host(public_url).ok_or_else(|| {
                format!("WEFT_DNS_NAMESERVERS is not set, and WEFT_PUBLIC_URL ({public_url}) names no host")
            })?],
        };
        let private = match get("WEFT_DNS_PRIVATE_ADDRESSES").as_deref().map(str::trim) {
            None | Some("" | "0" | "false") => false,
            Some("1" | "true") => true,
            Some(other) => return Err(format!("WEFT_DNS_PRIVATE_ADDRESSES is 1 or 0, not `{other}`")),
        };
        Ok(Some(Self { listen, nameservers, private }))
    }
}

/// The host of `url`, with no port, user or path.
fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => authority.split(':').next()?,
    };
    (!host.is_empty()).then(|| host.to_owned())
}

/// One pass: what it changed in `dns`, or why it could not finish.
pub async fn publish_once<S: Stores, D: Dns>(
    state: &AppState<S>,
    dns: &D,
    private: bool,
) -> Result<Vec<ZoneChange>, NamesError> {
    let domains = OurDomains { platform: &state.domains.platform, previews: &state.domains.previews };
    let names = Names {
        projects: &*state.projects,
        deployments: &*state.deployments,
        servers: &*state.servers,
        dns,
        domains,
        private,
    };
    names.reconcile(state.clock.now()).await
}

/// Passes until the process stops: one at once, then one every `EVERY` and one whenever something changes,
/// here or on another control plane. Each says in the log what it changed.
pub async fn run<S: Stores, D: Dns>(state: AppState<S>, dns: D, private: bool) {
    // Subscribed before the first pass reads anything, so a change made during it is heard.
    let mut changed = state.changes.subscribe_all();
    loop {
        match publish_once(&state, &dns, private).await {
            Ok(changes) => {
                for change in changes {
                    let at: Vec<String> = change.addresses.iter().map(ToString::to_string).collect();
                    match at.is_empty() {
                        true => eprintln!("names: {} removed", change.name),
                        false => eprintln!("names: {} → {}", change.name, at.join(", ")),
                    }
                }
            }
            Err(error) => eprintln!("names: {error}"),
        }
        if state.changes.closing() {
            return;
        }
        tokio::select! {
            () = tokio::time::sleep(EVERY) => {}
            _ = changed.changed() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(vars: &[(&str, &str)]) -> Result<Option<Settings>, String> {
        let get = |key: &str| vars.iter().find(|(k, _)| *k == key).map(|(_, v)| (*v).to_owned());
        Settings::from_env(get, "https://api.weft.sh:8443/v1")
    }

    #[test]
    fn answers_no_dns_unless_told_where() {
        assert_eq!(settings(&[]), Ok(None));
        assert_eq!(settings(&[("WEFT_DNS_LISTEN", " ")]), Ok(None));
    }

    #[test]
    fn names_its_own_host_as_the_name_server_unless_told_others() {
        let own = settings(&[("WEFT_DNS_LISTEN", "0.0.0.0:53")]).unwrap().unwrap();
        assert_eq!(
            own,
            Settings {
                listen: "0.0.0.0:53".parse().unwrap(),
                nameservers: vec!["api.weft.sh".into()],
                private: false
            }
        );
        let named = settings(&[
            ("WEFT_DNS_LISTEN", "[::]:53"),
            ("WEFT_DNS_NAMESERVERS", "ns1.weft.sh, ns2.weft.sh,"),
            ("WEFT_DNS_PRIVATE_ADDRESSES", "1"),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(named.nameservers, ["ns1.weft.sh", "ns2.weft.sh"]);
        assert!(named.private);
    }

    #[test]
    fn says_what_is_wrong_with_a_setting() {
        assert!(settings(&[("WEFT_DNS_LISTEN", "53")]).unwrap_err().contains("0.0.0.0:53"));
        let switch = settings(&[("WEFT_DNS_LISTEN", "0.0.0.0:53"), ("WEFT_DNS_PRIVATE_ADDRESSES", "yes")]);
        assert!(switch.unwrap_err().contains("1 or 0"));
    }

    #[test]
    fn finds_the_host_of_a_url() {
        assert_eq!(host("https://api.weft.sh:8443/v1").as_deref(), Some("api.weft.sh"));
        assert_eq!(host("http://user@[::1]:4700").as_deref(), Some("::1"));
        assert_eq!(host("http://"), None);
    }
}
