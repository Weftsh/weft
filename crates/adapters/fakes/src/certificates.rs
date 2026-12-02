//! A certificate authority for tests. It checks each challenge through the server's own `Http01`, as an
//! ACME authority would over HTTP, and signs with a root of its own, which a test's client can trust, so a
//! router's TLS is tried with a real handshake.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, DnType, IsCa, KeyPair};
use weft_domain::Timestamp;
use weft_ports::{CertError, CertificateAuthority, Http01, IssuedCertificate};

use crate::lock;

pub struct TestCa {
    root: CertifiedIssuer<'static, KeyPair>,
    orders: AtomicU64,
    /// What the certificates it issues say they are valid until.
    not_after: Mutex<Timestamp>,
    issued: Mutex<Vec<String>>,
}

impl std::fmt::Debug for TestCa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestCa").field("issued", &*lock(&self.issued)).finish_non_exhaustive()
    }
}

/// 2100-01-01: far enough that nothing renews unless a test says so.
const FAR_FUTURE: Timestamp = Timestamp::from_millis(4_102_444_800_000);

impl TestCa {
    /// A new authority with a root of its own. `None` only if the platform cannot make a key.
    pub fn new() -> Option<Self> {
        let mut params = CertificateParams::new(Vec::<String>::new()).ok()?;
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.distinguished_name.push(DnType::CommonName, "Weft test authority");
        let root = CertifiedIssuer::self_signed(params, KeyPair::generate().ok()?).ok()?;
        Some(Self {
            root,
            orders: AtomicU64::new(0),
            not_after: Mutex::new(FAR_FUTURE),
            issued: Mutex::default(),
        })
    }

    /// The root its certificates chain to, in PEM, for a client to trust.
    pub fn root_pem(&self) -> String {
        self.root.pem()
    }

    /// From now on, certificates say they are valid until `not_after`.
    pub fn valid_until(&self, not_after: Timestamp) {
        *lock(&self.not_after) = not_after;
    }

    /// Every host it has issued a certificate for, in order.
    pub fn issued(&self) -> Vec<String> {
        lock(&self.issued).clone()
    }
}

fn unavailable(error: impl std::fmt::Display) -> CertError {
    CertError::Unavailable(error.to_string())
}

impl CertificateAuthority for TestCa {
    async fn issue(&self, host: &str, http01: &dyn Http01) -> Result<IssuedCertificate, CertError> {
        let token = format!("token-{}", self.orders.fetch_add(1, Ordering::Relaxed));
        let key_authorization = format!("{token}.test-thumbprint");
        http01.put(&token, &key_authorization);
        let answered = http01.answer(&token);
        http01.remove(&token);
        if answered.as_deref() != Some(key_authorization.as_str()) {
            let detail = "the challenge at /.well-known/acme-challenge/ was not answered".to_owned();
            return Err(CertError::Refused { host: host.to_owned(), detail });
        }
        let key = KeyPair::generate().map_err(unavailable)?;
        let leaf = CertificateParams::new(vec![host.to_owned()])
            .and_then(|params| params.signed_by(&key, &self.root))
            .map_err(unavailable)?;
        lock(&self.issued).push(host.to_owned());
        Ok(IssuedCertificate {
            chain_pem: format!("{}{}", leaf.pem(), self.root.pem()),
            key_pem: key.serialize_pem(),
            not_after: *lock(&self.not_after),
        })
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::certificate_authority::ChallengeBoard;

    use super::*;

    async fn make() -> (TestCa, ChallengeBoard) {
        (TestCa::new().unwrap(), ChallengeBoard::for_host("shop.example.com"))
    }

    weft_testkit::certificate_authority_contract!(async make(), weft_testkit::block_on);
}
