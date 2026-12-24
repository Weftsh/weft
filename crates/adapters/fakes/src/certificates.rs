//! A certificate authority for tests. It checks each challenge through the server's own `Http01`, as an
//! ACME authority would over HTTP, and each DNS-01 value in the DNS it was given (`resolving`), and signs with a
//! root of its own, which a test's client can trust, so a router's TLS is tried with a real handshake.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, DnType, IsCa, KeyPair};
use weft_domain::Timestamp;
use weft_ports::{CertError, CertificateAuthority, Dns01, Http01, IssuedCertificate};

use crate::lock;

/// The TXT values DNS answers at a name.
type Lookup = Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Vec<String>> + Send>> + Send + Sync>;

/// What an order waits for before it is answered.
type Wait = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

pub struct TestCa {
    root: CertifiedIssuer<'static, KeyPair>,
    orders: AtomicU64,
    /// What the certificates it issues say they are valid until.
    not_after: Mutex<Timestamp>,
    issued: Mutex<Vec<String>>,
    /// Where it looks for DNS-01 values: none, and it finds none.
    dns: Option<Lookup>,
    /// Every DNS-01 value it found where it looked, with the name it was at.
    found: Mutex<Vec<(String, String)>>,
    /// Whether it refuses wildcards, as Let's Encrypt does past five a week for the same names.
    no_wildcards: AtomicBool,
    /// Whether it finds nobody at the address a host leads to, as when that is still at a server that stopped.
    finds_nobody: AtomicBool,
    /// How long it takes over an order: none, and it answers at once.
    wait: Option<Wait>,
    /// How many orders wait for that now.
    under_way: AtomicUsize,
}

/// An order the authority takes its time over, counted until it is answered or whoever made it is gone.
struct Order<'a>(&'a AtomicUsize);

impl<'a> Order<'a> {
    fn counted(orders: &'a AtomicUsize) -> Self {
        orders.fetch_add(1, Ordering::SeqCst);
        Self(orders)
    }
}

impl Drop for Order<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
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
            dns: None,
            found: Mutex::default(),
            no_wildcards: AtomicBool::new(false),
            finds_nobody: AtomicBool::new(false),
            wait: None,
            under_way: AtomicUsize::new(0),
        })
    }

    /// Checks DNS-01 values in what `lookup` answers for a name, as an authority asks DNS.
    #[must_use]
    pub fn resolving<F, A>(mut self, lookup: F) -> Self
    where
        F: Fn(String) -> A + Send + Sync + 'static,
        A: Future<Output = Vec<String>> + Send + 'static,
    {
        self.dns = Some(Arc::new(move |name| Box::pin(lookup(name))));
        self
    }

    /// Answers each order, with a certificate or a refusal, only once what `wait` gives for it has ended.
    #[must_use]
    pub fn taking_its_time<F, A>(mut self, wait: F) -> Self
    where
        F: Fn() -> A + Send + Sync + 'static,
        A: Future<Output = ()> + Send + 'static,
    {
        self.wait = Some(Arc::new(move || Box::pin(wait())));
        self
    }

    /// How many orders it is taking its time over now.
    pub fn under_way(&self) -> usize {
        self.under_way.load(Ordering::SeqCst)
    }

    async fn take_its_time(&self) {
        let Some(wait) = &self.wait else { return };
        let _order = Order::counted(&self.under_way);
        wait().await;
    }

    /// From now on, it refuses every wildcard, whatever DNS says.
    pub fn refuse_wildcards(&self) {
        self.no_wildcards.store(true, Ordering::SeqCst);
    }

    /// From now on, whether every HTTP-01 challenge is refused because nobody answers where the host leads.
    pub fn find_nobody(&self, nobody: bool) {
        self.finds_nobody.store(nobody, Ordering::SeqCst);
    }

    /// Every DNS-01 value it found, and the name it found it at, in order.
    pub fn found(&self) -> Vec<(String, String)> {
        lock(&self.found).clone()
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

impl TestCa {
    /// A certificate for `name`, signed by its root.
    fn sign(&self, name: &str) -> Result<IssuedCertificate, CertError> {
        let key = KeyPair::generate().map_err(unavailable)?;
        let leaf = CertificateParams::new(vec![name.to_owned()])
            .and_then(|params| params.signed_by(&key, &self.root))
            .map_err(unavailable)?;
        lock(&self.issued).push(name.to_owned());
        Ok(IssuedCertificate {
            chain_pem: format!("{}{}", leaf.pem(), self.root.pem()),
            key_pem: key.serialize_pem(),
            not_after: *lock(&self.not_after),
        })
    }
}

impl CertificateAuthority for TestCa {
    async fn issue_wildcard(&self, domain: &str, dns01: &dyn Dns01) -> Result<IssuedCertificate, CertError> {
        let wildcard = format!("*.{domain}");
        let order = self.orders.fetch_add(1, Ordering::Relaxed);
        // A value shaped as ACME's: the digest of a key authorization, 32 bytes in base64url.
        let mut digest = [0_u8; 32];
        digest[..8].copy_from_slice(&order.to_le_bytes());
        let value = weft_domain::base64url::encode(&digest);
        let name = weft_domain::challenge_name(domain);
        dns01.publish(&name, &value).await?;
        self.take_its_time().await;
        let answered = match &self.dns {
            Some(lookup) => lookup(name.clone()).await,
            None => Vec::new(),
        };
        dns01.take_back(&name, &value).await;
        if self.no_wildcards.load(Ordering::SeqCst) {
            let detail =
                "too many certificates already issued for this exact set of names this week".to_owned();
            return Err(CertError::Refused { host: wildcard, detail });
        }
        if !answered.contains(&value) {
            let detail = format!("the DNS-01 value was not found at {name}");
            return Err(CertError::Refused { host: wildcard, detail });
        }
        lock(&self.found).push((name, value));
        self.sign(&wildcard)
    }

    async fn issue(&self, host: &str, http01: &dyn Http01) -> Result<IssuedCertificate, CertError> {
        let token = format!("token-{}", self.orders.fetch_add(1, Ordering::Relaxed));
        let key_authorization = format!("{token}.test-thumbprint");
        http01.put(&token, &key_authorization);
        self.take_its_time().await;
        let answered = http01.answer(&token).filter(|_| !self.finds_nobody.load(Ordering::SeqCst));
        http01.remove(&token);
        if answered.as_deref() != Some(key_authorization.as_str()) {
            let detail = "the challenge at /.well-known/acme-challenge/ was not answered".to_owned();
            return Err(CertError::Refused { host: host.to_owned(), detail });
        }
        self.sign(host)
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::certificate_authority::ChallengeBoard;

    use super::*;

    async fn make() -> (TestCa, Arc<ChallengeBoard>) {
        let board = Arc::new(ChallengeBoard::for_host("shop.example.com"));
        let dns = Arc::clone(&board);
        let lookup = move |name: String| std::future::ready(dns.txt(&name));
        (TestCa::new().unwrap().resolving(lookup), board)
    }

    weft_testkit::certificate_authority_contract!(async make(), weft_testkit::block_on);

    #[test]
    fn answers_an_order_only_once_it_has_taken_its_time() {
        let board = ChallengeBoard::for_host("shop.example.com");
        let (let_go, waits) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (go, waiting) = (Arc::clone(&let_go), Arc::clone(&waits));
        let authority = TestCa::new().unwrap().taking_its_time(move || {
            let (go, waiting) = (Arc::clone(&go), Arc::clone(&waiting));
            std::future::poll_fn(move |_| {
                waiting.store(true, Ordering::SeqCst);
                if go.load(Ordering::SeqCst) { std::task::Poll::Ready(()) } else { std::task::Poll::Pending }
            })
        });
        let mut order = std::pin::pin!(authority.issue("shop.example.com", &board));
        let mut looked = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(order.as_mut().poll(&mut looked).is_pending() && waits.load(Ordering::SeqCst));
        assert_eq!((authority.under_way(), authority.issued()), (1, Vec::new()));
        let_go.store(true, Ordering::SeqCst);
        assert!(matches!(order.as_mut().poll(&mut looked), std::task::Poll::Ready(Ok(_))));
        assert_eq!(authority.under_way(), 0);
    }
}
