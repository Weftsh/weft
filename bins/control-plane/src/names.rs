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

/// Where Weft's names are published, and whether private addresses are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub publisher: Publisher,
    /// Whether servers at private addresses get names (`WEFT_DNS_PRIVATE_ADDRESSES=1`: a network of the
    /// operator's own, or a test on one machine). Off, only public addresses are published.
    pub private: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Publisher {
    /// The control plane answers DNS for Weft's domains itself.
    Answer {
        /// Where, over UDP and TCP (`WEFT_DNS_LISTEN`; port 53 on a server the domains' NS records name).
        listen: SocketAddr,
        /// The names its NS records give (`WEFT_DNS_NAMESERVERS`, comma-separated): the host of
        /// `WEFT_PUBLIC_URL` by default. A name inside Weft's own domains is refused: its address would have to
        /// live in the zone.
        nameservers: Vec<String>,
    },
    /// In the operator's Cloudflare zones (`WEFT_CLOUDFLARE_TOKEN`, a token with Zone → DNS → Edit on them),
    /// through Cloudflare's API or the one `WEFT_CLOUDFLARE_API_URL` names.
    Cloudflare { token: String, api: String },
}

impl std::fmt::Debug for Publisher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Answer { listen, nameservers } => {
                f.debug_struct("Answer").field("listen", listen).field("nameservers", nameservers).finish()
            }
            Self::Cloudflare { api, .. } => {
                f.debug_struct("Cloudflare").field("api", api).finish_non_exhaustive()
            }
        }
    }
}

impl Settings {
    /// Reads `WEFT_DNS_LISTEN` (with `WEFT_DNS_NAMESERVERS`) or `WEFT_CLOUDFLARE_TOKEN` (with
    /// `WEFT_CLOUDFLARE_API_URL`), and `WEFT_DNS_PRIVATE_ADDRESSES`: `None` when names are published nowhere.
    pub fn from_env(get: impl Fn(&str) -> Option<String>, public_url: &str) -> Result<Option<Self>, String> {
        let set = |key: &str| get(key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let publisher = match (set("WEFT_DNS_LISTEN"), set("WEFT_CLOUDFLARE_TOKEN")) {
            (None, None) => return Ok(None),
            (Some(_), Some(_)) => {
                return Err("WEFT_DNS_LISTEN and WEFT_CLOUDFLARE_TOKEN are both set: Weft's names are published \
                            in one place, so keep one"
                    .to_owned());
            }
            (Some(listen), None) => Publisher::Answer {
                listen: listen.parse().map_err(|_| {
                    format!("WEFT_DNS_LISTEN is an address and port, like 0.0.0.0:53, not `{listen}`")
                })?,
                nameservers: match set("WEFT_DNS_NAMESERVERS") {
                    Some(names) => names.split(',').map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned).collect(),
                    None => vec![host(public_url).ok_or_else(|| {
                        format!("WEFT_DNS_NAMESERVERS is not set, and WEFT_PUBLIC_URL ({public_url}) names no host")
                    })?],
                },
            },
            (None, Some(token)) => {
                let api = set("WEFT_CLOUDFLARE_API_URL").unwrap_or_else(|| weft_adapter_cloudflare::API.to_owned());
                if !api.starts_with("https://") && !api.starts_with("http://") {
                    return Err(format!("WEFT_CLOUDFLARE_API_URL is a URL, like {}, not `{api}`", weft_adapter_cloudflare::API));
                }
                Publisher::Cloudflare { token, api }
            }
        };
        let private = match set("WEFT_DNS_PRIVATE_ADDRESSES").as_deref() {
            None | Some("0" | "false") => false,
            Some("1" | "true") => true,
            Some(other) => return Err(format!("WEFT_DNS_PRIVATE_ADDRESSES is 1 or 0, not `{other}`")),
        };
        Ok(Some(Self { publisher, private }))
    }

    /// The least time between two passes: none when the control plane answers itself, and `API_SETTLE` when a
    /// provider's API does, so a burst of changes cannot run it out of calls.
    pub fn settle(&self) -> Duration {
        match self.publisher {
            Publisher::Answer { .. } => Duration::ZERO,
            Publisher::Cloudflare { .. } => API_SETTLE,
        }
    }
}

/// The least time between passes that call a provider's API. Each pass lists the zone once; Cloudflare allows
/// 1,200 calls in five minutes, and a pass every two seconds makes 150 with room for every change.
pub const API_SETTLE: Duration = Duration::from_secs(2);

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
/// here or on another control plane, at least `settle` apart. Each says in the log what it changed.
pub async fn run<S: Stores, D: Dns>(state: AppState<S>, dns: D, private: bool, settle: Duration) {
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
        // Changes heard meanwhile are still waiting below.
        tokio::time::sleep(settle).await;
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
    fn publishes_names_nowhere_unless_told_where() {
        assert_eq!(settings(&[]), Ok(None));
        assert_eq!(settings(&[("WEFT_DNS_LISTEN", " "), ("WEFT_CLOUDFLARE_TOKEN", "")]), Ok(None));
    }

    #[test]
    fn names_its_own_host_as_the_name_server_unless_told_others() {
        let own = settings(&[("WEFT_DNS_LISTEN", "0.0.0.0:53")]).unwrap().unwrap();
        let answer = Publisher::Answer {
            listen: "0.0.0.0:53".parse().unwrap(),
            nameservers: vec!["api.weft.sh".into()],
        };
        assert_eq!(own, Settings { publisher: answer, private: false });
        assert_eq!(own.settle(), Duration::ZERO, "a name server of its own is no API to spare");
        let named = settings(&[
            ("WEFT_DNS_LISTEN", "[::]:53"),
            ("WEFT_DNS_NAMESERVERS", "ns1.weft.sh, ns2.weft.sh,"),
            ("WEFT_DNS_PRIVATE_ADDRESSES", "1"),
        ])
        .unwrap()
        .unwrap();
        let Publisher::Answer { nameservers, .. } = &named.publisher else { panic!("{named:?}") };
        assert_eq!(nameservers, &["ns1.weft.sh", "ns2.weft.sh"]);
        assert!(named.private);
    }

    #[test]
    fn publishes_in_cloudflare_given_a_token_and_never_shows_it() {
        let cloudflare = settings(&[("WEFT_CLOUDFLARE_TOKEN", " cf-secret-token ")]).unwrap().unwrap();
        let api = weft_adapter_cloudflare::API.to_owned();
        assert_eq!(cloudflare.publisher, Publisher::Cloudflare { token: "cf-secret-token".into(), api });
        assert_eq!(cloudflare.settle(), API_SETTLE);
        assert!(!format!("{cloudflare:?}").contains("cf-secret-token"), "{cloudflare:?}");
        let stand_in = settings(&[
            ("WEFT_CLOUDFLARE_TOKEN", "t"),
            ("WEFT_CLOUDFLARE_API_URL", "http://127.0.0.1:4704/client/v4"),
        ]);
        let Publisher::Cloudflare { api, .. } = stand_in.unwrap().unwrap().publisher else {
            panic!("Cloudflare")
        };
        assert_eq!(api, "http://127.0.0.1:4704/client/v4");
    }

    #[test]
    fn says_what_is_wrong_with_a_setting() {
        assert!(settings(&[("WEFT_DNS_LISTEN", "53")]).unwrap_err().contains("0.0.0.0:53"));
        let switch = settings(&[("WEFT_DNS_LISTEN", "0.0.0.0:53"), ("WEFT_DNS_PRIVATE_ADDRESSES", "yes")]);
        assert!(switch.unwrap_err().contains("1 or 0"));
        let both = settings(&[("WEFT_DNS_LISTEN", "0.0.0.0:53"), ("WEFT_CLOUDFLARE_TOKEN", "t")]);
        assert!(both.unwrap_err().contains("keep one"));
        let api =
            settings(&[("WEFT_CLOUDFLARE_TOKEN", "t"), ("WEFT_CLOUDFLARE_API_URL", "api.cloudflare.com")]);
        assert!(api.unwrap_err().contains("is a URL"));
    }

    #[test]
    fn finds_the_host_of_a_url() {
        assert_eq!(host("https://api.weft.sh:8443/v1").as_deref(), Some("api.weft.sh"));
        assert_eq!(host("http://user@[::1]:4700").as_deref(), Some("::1"));
        assert_eq!(host("http://"), None);
    }
}
