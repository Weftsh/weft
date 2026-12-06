//! How the control plane checks custom domains (decision 0098), from its environment: DNS asked of
//! `WEFT_DOMAIN_RESOLVER` (`address:port`) or else the first nameserver in /etc/resolv.conf, as a visitor's machine
//! asks it; HTTPS asked on `WEFT_DOMAIN_HTTPS_PORT` (443), against the system's roots (or `SSL_CERT_FILE`'s); and a
//! private address of production's asked only where `WEFT_DNS_PRIVATE_ADDRESSES` publishes private addresses.

use std::net::SocketAddr;

use weft_adapter_fetch::TlsProbe;
use weft_adapter_nameserver::StubResolver;

use crate::domain_checks::DomainChecking;
use crate::names_settings::private_addresses;

/// What the environment says, read before anything is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub resolver: Option<SocketAddr>,
    pub https_port: u16,
    pub private: bool,
}

impl Settings {
    /// Reads `WEFT_DOMAIN_RESOLVER`, `WEFT_DOMAIN_HTTPS_PORT` and `WEFT_DNS_PRIVATE_ADDRESSES`.
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let set = |key: &str| get(key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let resolver = set("WEFT_DOMAIN_RESOLVER")
            .map(|v| {
                v.parse::<SocketAddr>().map_err(|_| {
                    format!("WEFT_DOMAIN_RESOLVER is an address and port, like 1.1.1.1:53, not `{v}`")
                })
            })
            .transpose()?;
        let https_port = set("WEFT_DOMAIN_HTTPS_PORT")
            .map(|v| v.parse::<u16>().map_err(|_| format!("WEFT_DOMAIN_HTTPS_PORT is a port, not `{v}`")))
            .transpose()?
            .unwrap_or(443);
        Ok(Self { resolver, https_port, private: private_addresses(&get)? })
    }

    /// The checks these settings make, and a line for the control plane's log saying where they ask; or why custom
    /// domains go unchecked (no resolver to ask, or no roots to check a certificate against).
    pub fn checking(&self) -> Result<(DomainChecking, String), String> {
        let resolver = match self.resolver {
            Some(server) => StubResolver::at(server),
            None => StubResolver::system().map_err(|e| format!("no resolver in /etc/resolv.conf ({e})"))?,
        };
        let probe = TlsProbe::on(self.https_port)
            .map_err(|e| format!("no roots to check certificates against ({e})"))?;
        let said = format!(
            "custom domains are checked with the resolver at {} and HTTPS on port {}",
            resolver.server(),
            self.https_port
        );
        Ok((DomainChecking::new(resolver, probe, self.private), said))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pairs: &[(&str, &str)]) -> Result<Settings, String> {
        let pairs: Vec<(String, String)> =
            pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        Settings::from_env(move |key| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()))
    }

    #[test]
    fn asks_the_systems_resolver_on_port_443_by_default() {
        assert_eq!(read(&[]), Ok(Settings { resolver: None, https_port: 443, private: false }));
    }

    #[test]
    fn takes_the_resolver_port_and_private_addresses_the_operator_names() {
        let settings = read(&[
            ("WEFT_DOMAIN_RESOLVER", "127.0.0.1:5354"),
            ("WEFT_DOMAIN_HTTPS_PORT", "8443"),
            ("WEFT_DNS_PRIVATE_ADDRESSES", "1"),
        ]);
        let resolver = Some("127.0.0.1:5354".parse().unwrap());
        assert_eq!(settings, Ok(Settings { resolver, https_port: 8443, private: true }));
        let (_, said) = settings.unwrap().checking().unwrap();
        assert_eq!(
            said,
            "custom domains are checked with the resolver at 127.0.0.1:5354 and HTTPS on port 8443"
        );
    }

    #[test]
    fn refuses_a_resolver_without_its_port_and_a_port_that_is_not_one() {
        assert!(read(&[("WEFT_DOMAIN_RESOLVER", "1.1.1.1")]).unwrap_err().contains("like 1.1.1.1:53"));
        assert!(read(&[("WEFT_DOMAIN_HTTPS_PORT", "https")]).unwrap_err().contains("not `https`"));
    }
}
