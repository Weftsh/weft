//! `CertificateAuthority` over ACME (decision 0018): Let's Encrypt by default, or any ACME authority. The
//! account is made once and kept on the server (its key in a file readable by the router alone); each host
//! is proved with an HTTP-01 challenge that the router answers on port 80, and the previews wildcard with a
//! DNS-01 value the control plane publishes (decision 0101).

use std::path::{Path, PathBuf};

use instant_acme::{
    Account, AccountCredentials, AuthorizationStatus, ChallengeType, HttpClient, Identifier, NewAccount,
    NewOrder, Order, OrderStatus,
};
use tokio::sync::Mutex;
use weft_domain::Timestamp;
use weft_ports::{CertError, CertificateAuthority, Dns01, Http01, IssuedCertificate};

mod patience;

use patience::Patience;

/// Let's Encrypt's directory.
pub const LETS_ENCRYPT: &str = "https://acme-v02.api.letsencrypt.org/directory";

pub struct AcmeAuthority {
    directory: String,
    account_file: PathBuf,
    /// A test authority's root (Pebble's), trusted besides the system's.
    root: Option<PathBuf>,
    contact: Option<String>,
    /// How the authority is reached, when not over HTTPS: a stand-in, in tests.
    http: Option<Box<dyn Fn() -> Box<dyn HttpClient> + Send + Sync>>,
    patience: Patience,
    account: Mutex<Option<Account>>,
}

impl std::fmt::Debug for AcmeAuthority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AcmeAuthority").field("directory", &self.directory).finish_non_exhaustive()
    }
}

fn unavailable(error: impl std::fmt::Display) -> CertError {
    CertError::Unavailable(error.to_string())
}

/// The problems an authority reports when a check of `host` failed (RFC 8555, section 6.7): the name's own, so
/// `Refused`, as the port promises for a challenge that goes unanswered. Anything else (a limit, a server error, a
/// bad nonce) is the authority's for now, so `Unavailable`.
fn not_ready(host: &str, error: instant_acme::Error) -> CertError {
    const FAILED_CHECKS: [&str; 8] = [
        "unauthorized",
        "connection",
        "dns",
        "incorrectResponse",
        "caa",
        "tls",
        "rejectedIdentifier",
        "unsupportedIdentifier",
    ];
    let failed = |kind: &str| {
        kind.strip_prefix("urn:ietf:params:acme:error:").is_some_and(|kind| FAILED_CHECKS.contains(&kind))
    };
    match &error {
        instant_acme::Error::Api(problem) if problem.r#type.as_deref().is_some_and(failed) => {
            CertError::Refused { host: host.to_owned(), detail: error.to_string() }
        }
        _ => unavailable(error),
    }
}

impl AcmeAuthority {
    /// The authority at `directory`, with the account kept in `account_file` (made on first use).
    pub fn new(directory: &str, account_file: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.to_owned(),
            account_file: account_file.into(),
            root: None,
            contact: None,
            http: None,
            patience: Patience::USUAL,
            account: Mutex::new(None),
        }
    }

    /// Reaches the authority through the clients `http` makes, in place of HTTPS: for a stand-in authority.
    #[must_use]
    pub fn through(mut self, http: impl Fn() -> Box<dyn HttpClient> + Send + Sync + 'static) -> Self {
        self.http = Some(Box::new(http));
        self
    }

    /// Trusts the root in `pem_file` for the authority's own address: for a test authority.
    #[must_use]
    pub fn trusting(mut self, pem_file: impl Into<PathBuf>) -> Self {
        self.root = Some(pem_file.into());
        self
    }

    /// Gives the authority an address to write to about the account (expiry notices).
    #[must_use]
    pub fn with_contact(mut self, email: &str) -> Self {
        self.contact = Some(format!("mailto:{email}"));
        self
    }

    async fn account(&self) -> Result<Account, CertError> {
        let mut cached = self.account.lock().await;
        if let Some(account) = cached.as_ref() {
            return Ok(account.clone());
        }
        let builder = match (&self.http, &self.root) {
            (Some(http), _) => Ok(Account::builder_with_http(http())),
            (None, Some(root)) => Account::builder_with_root(root),
            (None, None) => Account::builder(),
        }
        .map_err(unavailable)?;
        let kept = match tokio::fs::read(&self.account_file).await {
            Ok(bytes) => kept_for(&bytes, &self.directory)
                .map_err(|e| unavailable(format!("{}: {e}", self.account_file.display())))?,
            Err(_) => None,
        };
        let account = match kept {
            Some(credentials) => {
                let asking = builder.from_credentials(credentials);
                self.patience.answer("its directory", asking).await?.map_err(unavailable)?
            }
            None => {
                let contact: Vec<&str> = self.contact.iter().map(String::as_str).collect();
                let new = NewAccount {
                    contact: &contact,
                    terms_of_service_agreed: true,
                    only_return_existing: false,
                };
                let asking = builder.create(&new, self.directory.clone(), None);
                let (account, credentials) =
                    self.patience.answer("a new account", asking).await?.map_err(unavailable)?;
                keep(&self.account_file, &credentials)?;
                account
            }
        };
        *cached = Some(account.clone());
        Ok(account)
    }

    /// A new order for a certificate for `name`.
    async fn order(&self, name: &str) -> Result<Order, CertError> {
        let account = self.account().await?;
        let identifiers = [Identifier::Dns(name.to_owned())];
        let new = NewOrder::new(&identifiers);
        self.patience.answer("a new order", account.new_order(&new)).await?.map_err(unavailable)
    }

    /// Where `order` stands once the authority has checked what proves `name`.
    async fn ready(&self, order: &mut Order, name: &str) -> Result<OrderStatus, CertError> {
        let polling = self.patience.polling();
        let checked = self.patience.checks("whether the name is proved", order.poll_ready(&polling)).await?;
        checked.map_err(|error| not_ready(name, error))
    }
}

/// The account kept in `bytes`, if it was made at `directory`: one made at another authority (Let's Encrypt's staging,
/// before its production) is no account at this one, so a new account is made and kept in its place.
fn kept_for(bytes: &[u8], directory: &str) -> Result<Option<AccountCredentials>, serde_json::Error> {
    let kept: serde_json::Value = serde_json::from_slice(bytes)?;
    if kept.get("directory").and_then(serde_json::Value::as_str) != Some(directory) {
        return Ok(None);
    }
    serde_json::from_value(kept).map(Some)
}

/// Writes the account's credentials, readable by this user alone, atomically.
fn keep(path: &Path, credentials: &AccountCredentials) -> Result<(), CertError> {
    let json = serde_json::to_vec(credentials).map_err(unavailable)?;
    let temp = path.with_extension("tmp");
    let written = (|| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        std::io::Write::write_all(&mut options.open(&temp)?, &json)?;
        std::fs::rename(&temp, path)
    })();
    written.map_err(|e| unavailable(format!("cannot keep the ACME account in {}: {e}", path.display())))
}

/// When the first certificate in `chain_pem` stops being valid.
fn not_after(chain_pem: &str) -> Result<Timestamp, CertError> {
    let (_, pem) = x509_parser::pem::parse_x509_pem(chain_pem.as_bytes()).map_err(unavailable)?;
    let certificate = pem.parse_x509().map_err(unavailable)?;
    let seconds = certificate.validity().not_after.timestamp();
    Ok(Timestamp::from_millis(u64::try_from(seconds).unwrap_or(0).saturating_mul(1000)))
}

/// Answers every pending authorization of `order` through `http01`, noting each token it puts.
async fn prove(
    order: &mut Order,
    patience: Patience,
    http01: &dyn Http01,
    tokens: &mut Vec<String>,
) -> Result<(), CertError> {
    let mut authorizations = order.authorizations();
    while let Some(authorization) = patience.answer("what to prove", authorizations.next()).await? {
        let mut authorization = authorization.map_err(unavailable)?;
        if authorization.status == AuthorizationStatus::Valid {
            continue;
        }
        let host = format!("{:?}", authorization.identifier());
        let mut challenge = authorization.challenge(ChallengeType::Http01).ok_or_else(|| {
            CertError::Refused { host, detail: "the authority offers no HTTP-01 challenge for it".to_owned() }
        })?;
        http01.put(&challenge.token, challenge.key_authorization().as_str());
        tokens.push(challenge.token.clone());
        patience.answer("to check the challenge", challenge.set_ready()).await?.map_err(unavailable)?;
    }
    Ok(())
}

/// Publishes the DNS-01 value of every pending authorization of `order` through `dns01`, noting each it asks for.
async fn prove_dns(
    order: &mut Order,
    patience: Patience,
    dns01: &dyn Dns01,
    published: &mut Vec<(String, String)>,
) -> Result<(), CertError> {
    let mut authorizations = order.authorizations();
    while let Some(authorization) = patience.answer("what to prove", authorizations.next()).await? {
        let mut authorization = authorization.map_err(unavailable)?;
        if authorization.status == AuthorizationStatus::Valid {
            continue;
        }
        let Identifier::Dns(proved) = authorization.identifier().identifier.clone() else {
            return Err(unavailable("the authority asked to prove something that is not a name"));
        };
        let mut challenge =
            authorization.challenge(ChallengeType::Dns01).ok_or_else(|| CertError::Refused {
                host: proved.clone(),
                detail: "the authority offers no DNS-01 challenge".to_owned(),
            })?;
        let (name, value) = (weft_domain::challenge_name(&proved), challenge.key_authorization().dns_value());
        // Noted first: one asked for and given up on may be published yet, and is taken back with the rest.
        published.push((name.clone(), value.clone()));
        dns01.publish(&name, &value).await?;
        patience.answer("to check the challenge", challenge.set_ready()).await?.map_err(unavailable)?;
    }
    Ok(())
}

/// The certificate for a ready `order`, once the authority has issued it; `Refused` with `why` if it is not ready.
async fn certificate(
    order: &mut Order,
    patience: Patience,
    ready: OrderStatus,
    name: &str,
    why: &str,
) -> Result<IssuedCertificate, CertError> {
    if ready != OrderStatus::Ready {
        let detail = format!("the order is {ready:?}: {why}");
        return Err(CertError::Refused { host: name.to_owned(), detail });
    }
    let key_pem = patience.answer("to issue it", order.finalize()).await?.map_err(unavailable)?;
    let polling = patience.polling();
    let chain_pem =
        patience.checks("the certificate", order.poll_certificate(&polling)).await?.map_err(unavailable)?;
    Ok(IssuedCertificate { not_after: not_after(&chain_pem)?, chain_pem, key_pem })
}

impl CertificateAuthority for AcmeAuthority {
    async fn issue(&self, host: &str, http01: &dyn Http01) -> Result<IssuedCertificate, CertError> {
        let mut order = self.order(host).await?;
        let mut tokens = Vec::new();
        let proved = prove(&mut order, self.patience, http01, &mut tokens).await;
        let ready = match proved {
            Ok(()) => self.ready(&mut order, host).await,
            Err(error) => Err(error),
        };
        for token in &tokens {
            http01.remove(token);
        }
        let why = format!(
            "the authority could not fetch http://{host}/.well-known/acme-challenge/ from this server (is its DNS \
             pointed here, and port 80 open?)"
        );
        certificate(&mut order, self.patience, ready?, host, &why).await
    }

    async fn issue_wildcard(&self, domain: &str, dns01: &dyn Dns01) -> Result<IssuedCertificate, CertError> {
        let wildcard = format!("*.{domain}");
        let mut order = self.order(&wildcard).await?;
        let mut published = Vec::new();
        let proved = prove_dns(&mut order, self.patience, dns01, &mut published).await;
        let ready = match proved {
            Ok(()) => self.ready(&mut order, &wildcard).await,
            Err(error) => Err(error),
        };
        for (name, value) in &published {
            dns01.take_back(name, value).await;
        }
        let why = format!(
            "the authority did not find the DNS-01 value at {}",
            weft_domain::challenge_name(&wildcard)
        );
        certificate(&mut order, self.patience, ready?, &wildcard, &why).await
    }
}

#[cfg(test)]
mod tests {
    use super::{CertError, kept_for, not_ready};

    const KEPT: &str =
        r#"{"id":"https://acme.test/acct/1","key_pkcs8":"AAAA","directory":"https://acme.test/directory"}"#;

    #[test]
    fn uses_the_account_it_kept_at_the_same_authority() {
        assert!(kept_for(KEPT.as_bytes(), "https://acme.test/directory").unwrap().is_some());
    }

    #[test]
    fn makes_a_new_account_when_the_authority_has_changed() {
        // Let's Encrypt's staging, say, then its production: an account at one is no account at the other.
        assert!(kept_for(KEPT.as_bytes(), "https://other.test/directory").unwrap().is_none());
    }

    fn problem(kind: &str) -> instant_acme::Error {
        let json = format!(r#"{{"type":"urn:ietf:params:acme:error:{kind}","detail":"said","status":403}}"#);
        instant_acme::Error::Api(serde_json::from_str(&json).unwrap())
    }

    #[test]
    fn a_check_the_name_failed_is_refused_and_anything_else_unavailable() {
        // Pebble's answer when nothing answered the challenge: the name's, not the authority's.
        assert!(matches!(not_ready("shop.example", problem("unauthorized")), CertError::Refused { .. }));
        assert!(matches!(not_ready("shop.example", problem("connection")), CertError::Refused { .. }));
        assert!(matches!(not_ready("shop.example", problem("rateLimited")), CertError::Unavailable(_)));
        assert!(matches!(not_ready("shop.example", problem("serverInternal")), CertError::Unavailable(_)));
    }
}

#[cfg(test)]
#[path = "stand_in_tests.rs"]
mod stand_in_tests;

#[cfg(all(test, feature = "pebble"))]
#[path = "pebble_tests.rs"]
mod pebble_tests;
