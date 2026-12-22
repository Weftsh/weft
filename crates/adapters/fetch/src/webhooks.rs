//! `WebhookPoster` over the same public-only client as remote images (decision 0209): a POST to an HTTPS or HTTP
//! URL, connecting only to public addresses, following no redirect, and giving up after `WEBHOOK_POST_WITHIN`.

use std::io;
use std::net::IpAddr;
use std::sync::Arc;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper_util::client::legacy::Client;
use weft_domain::WEBHOOK_POST_WITHIN;
use weft_ports::{WebhookPostError, WebhookPoster};

use crate::{Connector, allowed, client, refused_as_private};

/// How much of an answer's body is read and discarded, so a chatty receiver cannot hold the connection.
const BODY_LIMIT: usize = 64 * 1024;

/// POSTs a signed webhook body, connecting only to public addresses (and any a test trusts).
#[derive(Debug, Clone)]
pub struct HttpWebhooks {
    client: Client<Connector, Full<Bytes>>,
    trusted: Arc<[IpAddr]>,
}

impl HttpWebhooks {
    /// Public addresses only. What the control plane uses.
    pub fn new() -> io::Result<Self> {
        Self::trusting(Vec::new())
    }

    /// Lets exactly `trusted` through as well: for tests against a server on this machine.
    pub fn trusting(trusted: Vec<IpAddr>) -> io::Result<Self> {
        let trusted: Arc<[IpAddr]> = trusted.into();
        Ok(Self { client: client(&trusted, WEBHOOK_POST_WITHIN)?, trusted })
    }
}

fn host_of(url: &str) -> Result<String, WebhookPostError> {
    let uri = hyper::Uri::try_from(url).map_err(|error| WebhookPostError::Failed(error.to_string()))?;
    let host =
        uri.host().ok_or_else(|| WebhookPostError::Failed("the webhook URL names no host".to_owned()))?;
    Ok(host.trim_matches(|c| c == '[' || c == ']').to_owned())
}

fn classify(error: &hyper_util::client::legacy::Error) -> WebhookPostError {
    if refused_as_private(error) {
        return WebhookPostError::Private;
    }
    let text = error.to_string();
    if text.to_ascii_lowercase().contains("timed out") {
        return WebhookPostError::TimedOut;
    }
    WebhookPostError::Failed(text)
}

impl WebhookPoster for HttpWebhooks {
    async fn post(&self, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<u16, WebhookPostError> {
        let host = host_of(url)?;
        if let Ok(ip) = host.parse::<IpAddr>()
            && !allowed(&self.trusted, ip)
        {
            return Err(WebhookPostError::Private);
        }
        let mut request = hyper::Request::builder()
            .method(hyper::Method::POST)
            .uri(url)
            .header(hyper::header::USER_AGENT, "weft-webhooks")
            .header(hyper::header::CONTENT_TYPE, "application/json");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request
            .body(Full::new(Bytes::copy_from_slice(body)))
            .map_err(|error| WebhookPostError::Failed(error.to_string()))?;
        let posted = async {
            let response = self.client.request(request).await.map_err(|error| classify(&error))?;
            // Status first: a chatty 2xx body past BODY_LIMIT must not become a Failed retry.
            let status = response.status().as_u16();
            match Limited::new(response.into_body(), BODY_LIMIT).collect().await {
                Ok(_) => {}
                Err(error) if error.is::<http_body_util::LengthLimitError>() => {}
                Err(error) => return Err(WebhookPostError::Failed(error.to_string())),
            }
            if (200..300).contains(&status) { Ok(status) } else { Err(WebhookPostError::Http(status)) }
        };
        match tokio::time::timeout(WEBHOOK_POST_WITHIN, posted).await {
            Ok(result) => result,
            Err(_) => Err(WebhookPostError::TimedOut),
        }
    }
}

#[cfg(test)]
#[path = "webhooks_tests.rs"]
mod tests;
