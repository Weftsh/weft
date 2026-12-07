//! The load suite's own client (decision 0118): what `tools/load-test.sh` times the router, an app and a wake storm
//! with. Requests go straight to the address given, through no proxy, with the `Host` header the router routes by.
//!
//! - **Latency**: `requests` requests, `concurrency` at a time, each connection kept alive for the next, after
//!   `warmup` requests that are not timed: what a visitor whose browser already has a connection waits.
//! - **Storm**: `requests` requests started together, each on a connection of its own: everyone arriving at once at
//!   an app that is frozen.

pub mod stats;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use http_body_util::{BodyExt, Empty};
use hyper::body::Bytes;
use hyper::header::{HOST, USER_AGENT};
use hyper::{Request, Uri};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;

pub use stats::{Answer, summary};

/// What each request asks for.
#[derive(Debug, Clone)]
pub struct Ask {
    pub url: Uri,
    /// The `Host` header, when it is not the URL's.
    pub host: Option<String>,
    /// Text an answer's body must hold to count as the one expected.
    pub expect: Option<String>,
    /// How long a request may take before it counts as unanswered.
    pub limit: Duration,
}

type Http = Client<HttpConnector, Empty<Bytes>>;

fn client(idle_per_host: usize) -> Http {
    let mut connector = HttpConnector::new();
    connector.set_nodelay(true);
    Client::builder(TokioExecutor::new()).pool_max_idle_per_host(idle_per_host).build(connector)
}

async fn once(client: &Http, ask: &Ask) -> Answer {
    let started = Instant::now();
    let asked = async {
        let mut request = Request::get(ask.url.clone()).header(USER_AGENT, "weft-load");
        if let Some(host) = &ask.host {
            request = request.header(HOST, host);
        }
        let response = client.request(request.body(Empty::new())?).await?;
        let status = response.status().as_u16();
        let body = response.into_body().collect().await?.to_bytes();
        let expected = ask
            .expect
            .as_ref()
            .is_none_or(|text| body.windows(text.len().max(1)).any(|window| window == text.as_bytes()));
        anyhow::Ok((status, expected))
    };
    let (status, expected) = match tokio::time::timeout(ask.limit, asked).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(_)) | Err(_) => (0, false),
    };
    Answer { status, expected, took: started.elapsed() }
}

/// `requests` timed requests, `concurrency` at a time on kept-alive connections, after `warmup` untimed ones.
pub async fn latency(ask: &Ask, requests: usize, concurrency: usize, warmup: usize) -> Vec<Answer> {
    let concurrency = concurrency.max(1);
    let http = client(concurrency);
    for _ in 0..warmup {
        once(&http, ask).await;
    }
    let next = Arc::new(AtomicUsize::new(0));
    let workers: Vec<_> = (0..concurrency)
        .map(|_| {
            let (http, ask, next) = (http.clone(), ask.clone(), next.clone());
            tokio::spawn(async move {
                let mut answers = Vec::new();
                while next.fetch_add(1, Ordering::Relaxed) < requests {
                    answers.push(once(&http, &ask).await);
                }
                answers
            })
        })
        .collect();
    let mut answers = Vec::with_capacity(requests);
    for worker in workers {
        answers.extend(worker.await.unwrap_or_default());
    }
    answers
}

/// `requests` requests started together, each on a fresh connection.
pub async fn storm(ask: &Ask, requests: usize) -> Vec<Answer> {
    let http = client(0);
    let start = Arc::new(tokio::sync::Barrier::new(requests.max(1)));
    let all: Vec<_> = (0..requests)
        .map(|_| {
            let (http, ask, start) = (http.clone(), ask.clone(), start.clone());
            tokio::spawn(async move {
                start.wait().await;
                once(&http, &ask).await
            })
        })
        .collect();
    let mut answers = Vec::with_capacity(requests);
    for one in all {
        if let Ok(answer) = one.await {
            answers.push(answer);
        }
    }
    answers
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
