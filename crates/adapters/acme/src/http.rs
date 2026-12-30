//! How the authority is reached: HTTPS, each call held to a time and its answer to a most. instant-acme's own client has
//! neither, so an authority that stopped answering mid-call held every certificate a server waits for, for good.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::connect::{Connect, HttpConnector};
use hyper_util::client::legacy::{Client, Error as ClientError};
use hyper_util::rt::TokioExecutor;
use instant_acme::{BodyWrapper, BytesResponse, Error, HttpClient};
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;

/// How long one call may take, its answer read to the end: Let's Encrypt's take a second or two.
const CALL_LIMIT: Duration = Duration::from_secs(30);

/// The most one answer may be: a certificate's chain, the longest of them, is a few kilobytes.
const MOST_ANSWER: usize = 1024 * 1024;

/// A client that gives up on a call after `within`, and on an answer longer than `MOST_ANSWER`.
pub(crate) struct Bounded<C> {
    client: Client<C, BodyWrapper<Bytes>>,
    within: Duration,
}

fn other(error: impl std::error::Error + Send + Sync + 'static) -> Error {
    Error::Other(Box::new(error))
}

/// Reaches an authority over HTTPS, trusting the system's roots, or the one in `root` alone (a test authority's).
pub(crate) fn https(root: Option<&Path>) -> Result<Bounded<HttpsConnector<HttpConnector>>, Error> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let connector = match root {
        None => HttpsConnectorBuilder::new().with_provider_and_native_roots(provider).map_err(other)?,
        Some(path) => {
            let mut roots = rustls::RootCertStore::empty();
            roots.add(CertificateDer::from_pem_file(path).map_err(other)?).map_err(other)?;
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(other)?
                .with_root_certificates(roots)
                .with_no_client_auth();
            HttpsConnectorBuilder::new().with_tls_config(config)
        }
    };
    Ok(bounded(connector.https_only().enable_http1().build(), CALL_LIMIT))
}

/// No connection is kept for the next call: the authority may be closing it just then, and nobody knows whether an order
/// lost so was taken.
pub(crate) fn bounded<C: Connect + Clone>(connector: C, within: Duration) -> Bounded<C> {
    let client = Client::builder(TokioExecutor::new()).pool_max_idle_per_host(0).build(connector);
    Bounded { client, within }
}

/// The whole answer, read to its end up to the most one may be.
async fn read(
    answering: impl Future<Output = Result<Response<Incoming>, ClientError>>,
) -> Result<BytesResponse, Error> {
    let (parts, body) = answering.await.map_err(other)?.into_parts();
    let body = Limited::new(body, MOST_ANSWER).collect().await.map_err(Error::Other)?;
    Ok(BytesResponse { parts, body: Box::new(body.to_bytes()) })
}

impl<C: Connect + Clone + Send + Sync + 'static> HttpClient for Bounded<C> {
    fn request(
        &self,
        request: Request<BodyWrapper<Bytes>>,
    ) -> Pin<Box<dyn Future<Output = Result<BytesResponse, Error>> + Send>> {
        let (answering, within) = (self.client.request(request), self.within);
        Box::pin(async move {
            tokio::time::timeout(within, read(answering)).await.unwrap_or_else(|_| {
                let late =
                    format!("the authority did not finish an answer within {} seconds", within.as_secs());
                Err(other(std::io::Error::new(std::io::ErrorKind::TimedOut, late)))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::closing::Closing;
    use weft_testkit::endless::Endless;
    use weft_testkit::time_that_ran::Limit;

    use super::*;

    async fn ask(url: &str, within: Duration) -> String {
        let client = bounded(HttpConnector::new(), within);
        let request = Request::get(url).body(BodyWrapper::default()).unwrap();
        match client.request(request).await {
            Ok(_) => panic!("it answered"),
            Err(error) => error.to_string(),
        }
    }

    #[tokio::test]
    async fn gives_up_on_an_authority_that_never_answers() {
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/directory", silent.local_addr().unwrap());
        let asked = Limit::of(Duration::from_secs(10)).wait_for(ask(&url, Duration::from_millis(200))).await;
        assert!(asked.expect("still asking").contains("did not finish an answer"));
    }

    #[tokio::test]
    async fn reads_no_more_of_an_answer_than_its_most() {
        let authority = Endless::start();
        let refused = ask(&authority.url, CALL_LIMIT).await;
        assert!(refused.contains("length limit exceeded"), "{refused}");
        // Off this thread, which hyper needs to close the connection it gave up on.
        let cut_off = tokio::task::spawn_blocking(move || authority.assert_cut_off_at(MOST_ANSWER as u64));
        cut_off.await.unwrap();
    }

    #[test]
    fn makes_a_client_that_trusts_the_systems_roots() {
        assert!(https(None).is_ok());
        assert!(https(Some(Path::new("/nowhere/root.pem"))).is_err());
    }

    /// Orders a certificate as instant-acme does: a POST with a body.
    async fn order(client: &impl HttpClient, authority: &Closing) -> Result<Bytes, Error> {
        let order = Request::post(format!("{}/new-order", authority.url));
        let mut answer = client.request(order.body(BodyWrapper::from(b"{}".to_vec())).unwrap()).await?;
        answer.body.into_bytes().await.map_err(Error::Other)
    }

    /// An authority lets go of a connection nothing was asked on for a while, and may do so just as an order arrives.
    #[tokio::test]
    async fn asks_on_no_connection_the_authority_may_be_closing() {
        let authority = Closing::after(1, "{}");
        let client = bounded(HttpConnector::new(), CALL_LIMIT);
        for which in ["the first order", "the second order"] {
            assert_eq!(order(&client, &authority).await.expect(which), "{}");
        }
        assert_eq!(authority.arrived(), ["POST /new-order", "POST /new-order"]);
    }

    /// An order lost on the way may have been taken: sent again by itself, it would be a second one.
    #[tokio::test]
    async fn an_order_lost_on_the_way_is_not_sent_again() {
        let authority = Closing::after(0, "{}");
        let client = bounded(HttpConnector::new(), CALL_LIMIT);
        order(&client, &authority).await.expect_err("the order was lost");
        assert_eq!(authority.arrived(), ["POST /new-order"]);
    }
}
