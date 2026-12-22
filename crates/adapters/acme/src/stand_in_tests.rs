//! The contract against an ACME authority of the tests' own, in this process: the adapter reaches it through the
//! client `AcmeAuthority::through` is given, with no network, so it runs with every test. It answers RFC 8555's
//! resources the way Pebble does for what the adapter asks (an account, an order, its authorization and challenges,
//! finalizing, the certificate), holds every request to a nonce it handed out and to the URL it was sent to, and
//! checks each challenge against the test's board: an answer for its HTTP-01 token, a SHA-256-sized DNS-01 value at
//! `_acme-challenge.<name>`. What it cannot check (signatures, the key authorization's thumbprint, the CSR) the run
//! against Pebble does (`pebble_tests.rs`).

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex as Locked};

use axum::body::{Body, Bytes};
use axum::http::{Method, Request, Response, StatusCode};
use instant_acme::{BodyWrapper, BytesResponse, Error, HttpClient};
use serde_json::{Value, json};
use weft_testkit::TempDir;
use weft_testkit::certificate_authority::ChallengeBoard;

use super::*;

const BASE: &str = "https://acme.test";

/// What the stand-in issues for every order: a certificate whose key was thrown away as it was made (the adapter
/// reads the public part alone), good until 29 July 2051, 16:45:45 UTC.
const ISSUED: &str = "-----BEGIN CERTIFICATE-----
MIIBiDCCAS+gAwIBAgIURpwg2UHfjpMG0gf+4zoPhgIreLwwCgYIKoZIzj0EAwIw
GTEXMBUGA1UEAwwOc2hvcC5hY21lLnRlc3QwIBcNMjYxMjA3MTY0NTQ1WhgPMjA1
MTA3MjkxNjQ1NDVaMBkxFzAVBgNVBAMMDnNob3AuYWNtZS50ZXN0MFkwEwYHKoZI
zj0CAQYIKoZIzj0DAQcDQgAE9y4n/f/hKDC+PRPGDOPrhb6+GR64uEvsJj53niQi
cxCBd+bXmtXT3v3okgf19XIAQ8pJaFWTkyC3rNZu0jcAKqNTMFEwHQYDVR0OBBYE
FN/d/gwZLIL2HZfZTfPynZzDNSWlMB8GA1UdIwQYMBaAFN/d/gwZLIL2HZfZTfPy
nZzDNSWlMA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDRwAwRAIgLlt2XBCs
bsVmwLdlSREyVcgTEdUPRqmyV+ZyLX/y34ACIFbUy+FwBLyORyOSo9o8ULOZvQkx
lUdKU18s3mPE/vK/
-----END CERTIFICATE-----
";
const ISSUED_UNTIL_SECONDS: u64 = 2_574_261_945;

/// One order and its one authorization: the name it proves, and where it stands.
#[derive(Debug)]
struct Pending {
    name: String,
    wildcard: bool,
    /// Whether its challenge was checked, and passed.
    passed: Option<bool>,
    finalized: bool,
}

#[derive(Debug, Default)]
struct Books {
    nonces: BTreeSet<String>,
    handed_out: u64,
    /// The contact each account was made with, in order.
    accounts: Vec<Value>,
    orders: Vec<Pending>,
}

#[derive(Debug)]
struct StandIn {
    board: Arc<ChallengeBoard>,
    /// The kinds of challenge it offers to prove a name.
    offers: &'static [&'static str],
    /// Where it takes a request and never answers it, by the start of its path.
    silent_at: Locked<Option<&'static str>>,
    books: Locked<Books>,
}

/// What it answers: a status, a header or two, a body.
type Answer = (StatusCode, Vec<(&'static str, String)>, Vec<u8>);

fn problem(status: StatusCode, kind: &str, detail: &str) -> Answer {
    let body = json!({ "type": format!("urn:ietf:params:acme:error:{kind}"), "detail": detail, "status": status.as_u16() });
    (status, vec![("Content-Type", "application/problem+json".to_owned())], body.to_string().into_bytes())
}

fn ok(status: StatusCode, body: &Value) -> Answer {
    (status, vec![("Content-Type", "application/json".to_owned())], body.to_string().into_bytes())
}

fn decoded(part: &Value) -> Option<Value> {
    let text = part.as_str()?;
    if text.is_empty() {
        return Some(Value::Null);
    }
    serde_json::from_slice(&weft_domain::base64url::decode(text)?).ok()
}

impl StandIn {
    fn new(board: &Arc<ChallengeBoard>, offers: &'static [&'static str]) -> Arc<Self> {
        let board = Arc::clone(board);
        Arc::new(Self { board, offers, silent_at: Locked::default(), books: Locked::default() })
    }

    fn nonce(&self) -> String {
        let mut books = self.books.lock().unwrap();
        books.handed_out += 1;
        let nonce = format!("nonce-{}", books.handed_out);
        books.nonces.insert(nonce.clone());
        nonce
    }

    fn answer(&self, method: &Method, url: &str, body: &[u8]) -> Answer {
        let path = url.strip_prefix(BASE).unwrap_or(url);
        match (method, path) {
            (&Method::GET, "/directory") => ok(
                StatusCode::OK,
                &json!({ "newNonce": format!("{BASE}/nonce"), "newAccount": format!("{BASE}/account"),
                    "newOrder": format!("{BASE}/order") }),
            ),
            (&Method::HEAD, "/nonce") => (StatusCode::OK, Vec::new(), Vec::new()),
            (&Method::POST, _) => self.signed(url, path, body),
            _ => problem(StatusCode::NOT_FOUND, "malformed", "no such resource"),
        }
    }

    /// A JWS-signed POST: held to its nonce and URL, then answered.
    fn signed(&self, url: &str, path: &str, body: &[u8]) -> Answer {
        let Ok(jws) = serde_json::from_slice::<Value>(body) else {
            return problem(StatusCode::BAD_REQUEST, "malformed", "not JSON");
        };
        let (Some(protected), Some(payload)) = (decoded(&jws["protected"]), decoded(&jws["payload"])) else {
            return problem(StatusCode::BAD_REQUEST, "malformed", "not a flattened JWS");
        };
        if protected["url"] != url {
            return problem(StatusCode::BAD_REQUEST, "unauthorized", "signed for another URL");
        }
        let nonce = protected["nonce"].as_str().unwrap_or_default();
        if !self.books.lock().unwrap().nonces.remove(nonce) {
            return problem(StatusCode::BAD_REQUEST, "badNonce", "a nonce this authority did not hand out");
        }
        if path == "/account" {
            if protected["jwk"].is_null() {
                return problem(StatusCode::BAD_REQUEST, "malformed", "a new account names its key");
            }
            let mut books = self.books.lock().unwrap();
            books.accounts.push(payload["contact"].clone());
            let location = format!("{BASE}/account/{}", books.accounts.len());
            let (status, mut headers, body) = ok(StatusCode::CREATED, &json!({ "status": "valid" }));
            headers.push(("Location", location));
            return (status, headers, body);
        }
        if !protected["kid"].as_str().is_some_and(|kid| kid.starts_with(&format!("{BASE}/account/"))) {
            return problem(StatusCode::BAD_REQUEST, "malformed", "signed by no account");
        }
        self.resource(path, &payload)
    }

    fn resource(&self, path: &str, payload: &Value) -> Answer {
        let mut parts = path.trim_start_matches('/').split('/');
        let (kind, id, challenge) = (parts.next(), parts.next(), parts.next());
        if kind == Some("order") && id.is_none() {
            let asked = payload["identifiers"][0]["value"].as_str().unwrap_or_default();
            let (name, wildcard) = asked.strip_prefix("*.").map_or((asked, false), |domain| (domain, true));
            let mut books = self.books.lock().unwrap();
            let pending = Pending { name: name.to_owned(), wildcard, passed: None, finalized: false };
            books.orders.push(pending);
            let id = books.orders.len() - 1;
            let (status, mut headers, body) = ok(StatusCode::CREATED, &order(id, &books.orders[id]));
            headers.push(("Location", format!("{BASE}/order/{id}")));
            return (status, headers, body);
        }
        let Some(id) = id.and_then(|id| id.parse::<usize>().ok()) else {
            return problem(StatusCode::NOT_FOUND, "malformed", "no such resource");
        };
        let mut books = self.books.lock().unwrap();
        let Some(pending) = books.orders.get_mut(id) else {
            return problem(StatusCode::NOT_FOUND, "malformed", "no such order");
        };
        match (kind, challenge) {
            (Some("order"), None) => ok(StatusCode::OK, &order(id, pending)),
            (Some("authz"), None) => ok(StatusCode::OK, &self.authorization(id, pending)),
            (Some("challenge"), Some(kind)) => {
                pending.passed = Some(self.passes(id, pending, kind));
                let token = token(id);
                ok(
                    StatusCode::OK,
                    &json!({ "type": kind, "url": challenge_url(id, kind), "token": token,
                    "status": "processing" }),
                )
            }
            (Some("finalize"), None) if pending.passed == Some(true) && payload["csr"].is_string() => {
                pending.finalized = true;
                ok(StatusCode::OK, &order(id, pending))
            }
            (Some("finalize"), None) => problem(StatusCode::FORBIDDEN, "orderNotReady", "not ready"),
            (Some("cert"), None) if pending.finalized => (
                StatusCode::OK,
                vec![("Content-Type", "application/pem-certificate-chain".to_owned())],
                ISSUED.as_bytes().to_vec(),
            ),
            _ => problem(StatusCode::NOT_FOUND, "malformed", "no such resource"),
        }
    }

    /// The kinds of challenge offered for `pending`: a wildcard is proved by DNS alone (RFC 8555, section 7.1.3).
    fn offered(&self, pending: &Pending) -> Vec<&'static str> {
        self.offers.iter().copied().filter(|kind| !pending.wildcard || *kind == "dns-01").collect()
    }

    fn authorization(&self, id: usize, pending: &Pending) -> Value {
        let status = match pending.passed {
            None => "pending",
            Some(true) => "valid",
            Some(false) => "invalid",
        };
        let challenges: Vec<Value> = self
            .offered(pending)
            .into_iter()
            .map(|kind| json!({ "type": kind, "url": challenge_url(id, kind), "token": token(id), "status": "pending" }))
            .collect();
        json!({ "identifier": { "type": "dns", "value": pending.name }, "status": status,
            "wildcard": pending.wildcard, "challenges": challenges })
    }

    /// What the authority finds when it checks a challenge of `kind` for `pending`, as Pebble would.
    fn passes(&self, id: usize, pending: &Pending, kind: &str) -> bool {
        if !self.offered(pending).contains(&kind) {
            return false;
        }
        match kind {
            "http-01" => {
                self.board.answer(&token(id)).is_some_and(|said| said.starts_with(&format!("{}.", token(id))))
            }
            _ => {
                self.board.txt(&format!("_acme-challenge.{}", pending.name)).iter().any(|value| {
                    weft_domain::base64url::decode(value).is_some_and(|digest| digest.len() == 32)
                })
            }
        }
    }
}

fn token(id: usize) -> String {
    format!("token-{id}")
}

fn challenge_url(id: usize, kind: &str) -> String {
    format!("{BASE}/challenge/{id}/{kind}")
}

fn order(id: usize, pending: &Pending) -> Value {
    let status = match (pending.passed, pending.finalized) {
        (_, true) => "valid",
        (Some(true), false) => "ready",
        (Some(false), _) => "invalid",
        (None, _) => "pending",
    };
    let shown = if pending.wildcard { format!("*.{}", pending.name) } else { pending.name.clone() };
    let mut order = json!({ "status": status, "identifiers": [{ "type": "dns", "value": shown }],
        "authorizations": [format!("{BASE}/authz/{id}")], "finalize": format!("{BASE}/finalize/{id}") });
    if pending.finalized {
        order["certificate"] = json!(format!("{BASE}/cert/{id}"));
    }
    if pending.passed == Some(false) {
        let detail = format!("the challenge for {shown} went unanswered");
        order["error"] =
            json!({ "type": "urn:ietf:params:acme:error:unauthorized", "detail": detail, "status": 403 });
    }
    order
}

/// The stand-in as an HTTP client: each request answered in this process.
#[derive(Debug, Clone)]
struct Client(Arc<StandIn>);

impl HttpClient for Client {
    fn request(
        &self,
        request: Request<BodyWrapper<Bytes>>,
    ) -> Pin<Box<dyn Future<Output = Result<BytesResponse, Error>> + Send>> {
        let stand_in = Arc::clone(&self.0);
        Box::pin(async move {
            let (asked, body) = request.into_parts();
            let body = axum::body::to_bytes(Body::new(body), usize::MAX)
                .await
                .map_err(|e| Error::Other(e.into()))?;
            let silent_at = *stand_in.silent_at.lock().unwrap();
            if silent_at.is_some_and(|start| asked.uri.path().starts_with(start)) {
                std::future::pending::<()>().await;
            }
            let (status, headers, answer) = stand_in.answer(&asked.method, &asked.uri.to_string(), &body);
            let mut response = Response::builder().status(status).header("Replay-Nonce", stand_in.nonce());
            for (name, value) in headers {
                response = response.header(name, value);
            }
            let (parts, ()) = response.body(()).map_err(|e| Error::Other(e.into()))?.into_parts();
            Ok(BytesResponse { parts, body: Box::new(Bytes::from(answer)) })
        })
    }
}

/// An authority that keeps its account in a folder of its own, removed with it.
struct Held {
    authority: AcmeAuthority,
    stand_in: Arc<StandIn>,
    folder: TempDir,
}

impl CertificateAuthority for Held {
    async fn issue(&self, host: &str, http01: &dyn Http01) -> Result<IssuedCertificate, CertError> {
        self.authority.issue(host, http01).await
    }

    async fn issue_wildcard(&self, domain: &str, dns01: &dyn Dns01) -> Result<IssuedCertificate, CertError> {
        self.authority.issue_wildcard(domain, dns01).await
    }
}

fn authority(stand_in: &Arc<StandIn>, account_file: &Path) -> AcmeAuthority {
    let shared = Arc::clone(stand_in);
    AcmeAuthority::new(&format!("{BASE}/directory"), account_file)
        .through(move || Box::new(Client(Arc::clone(&shared))))
}

fn held(offers: &'static [&'static str]) -> (Held, Arc<ChallengeBoard>) {
    let board = Arc::new(ChallengeBoard::for_host("shop.acme.test"));
    let stand_in = StandIn::new(&board, offers);
    let folder = TempDir::new("acme-account");
    let authority = authority(&stand_in, &folder.path().join("account.json"));
    (Held { authority, stand_in, folder }, board)
}

async fn make() -> (Held, Arc<ChallengeBoard>) {
    held(&["http-01", "dns-01"])
}

fn run<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::certificate_authority_contract!(async make(), run);

#[path = "stand_in_cases_tests.rs"]
mod cases;
