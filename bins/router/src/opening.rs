//! New connections to an app, opened no faster than it takes them (decision 0166). An app's network is joined to the
//! server's by pasta, which takes each of the router's connections at once and only then opens its own to the app: the
//! fifty requests held while an app woke became fifty connections at once, and an app that keeps a short queue of
//! connections it has not taken yet (Python's `http.server` keeps five) had the rest dropped, which the kernel tries
//! again a second later, then three, then seven. When the router reached the app itself, the app's queue held the
//! router's connections back, and the requests behind them took the connections the first ones had finished with.
//! So the router holds itself back instead: a few connections to one address may be new at once, and each further one
//! waits for one of them to hear back from the app, or for a few milliseconds to pass, while the connection pool hands
//! any request a connection that comes free first.

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::http::Uri;
use hyper::rt::{Read, ReadBufCursor, Write};
use hyper_util::client::legacy::connect::{Connected, Connection, HttpConnector};
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;
use tokio::sync::Notify;
use tokio::time::Instant;

/// How many connections to one address may be new at once: fewer than the five connections Python's `http.server`
/// queues untaken, the shortest queue a web server keeps by default.
const AT_ONCE: usize = 4;
/// How long a connection counts as new while the app has not answered on it: past this, another may be opened, so an
/// app slow to answer is sent [`AT_ONCE`] more connections every 20 ms, never made to wait for its first answers. An
/// app that takes none for longer than this is sent more than a queue of five holds, and the kernel tries the rest
/// again a second later: behind pasta nothing but an answer says a connection was taken, so the router cannot tell it
/// from one slow to answer. At 5 ms, beside six busy loops on four processors, a test of fifty requests saw that in
/// six runs of thirty.
const SETTLING: Duration = Duration::from_millis(20);

/// The connections to each address that are new: opened, and not yet heard back from.
pub(crate) struct Openings {
    /// [`SETTLING`], but in a test that must not depend on how fast its machine is.
    settling: Duration,
    addresses: Mutex<HashMap<String, Vec<(u64, Instant)>>>,
    ids: AtomicU64,
    heard: Notify,
}

impl Default for Openings {
    fn default() -> Self {
        Self::settling_in(SETTLING)
    }
}

impl Openings {
    fn settling_in(settling: Duration) -> Self {
        Self { settling, addresses: Mutex::default(), ids: AtomicU64::default(), heard: Notify::default() }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Vec<(u64, Instant)>>> {
        self.addresses.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until another connection to `address` may be opened, and counts it as new until what it returns is dropped.
    async fn open(self: &Arc<Self>, address: &str) -> Opening {
        loop {
            let heard = self.heard.notified();
            tokio::pin!(heard);
            heard.as_mut().enable();
            let settled = {
                let mut addresses = self.lock();
                let now = Instant::now();
                let new = addresses.entry(address.to_owned()).or_default();
                new.retain(|(_, since)| now.duration_since(*since) < self.settling);
                if new.len() < AT_ONCE {
                    let id = self.ids.fetch_add(1, Ordering::Relaxed);
                    new.push((id, now));
                    return Opening { openings: Arc::clone(self), address: address.to_owned(), id };
                }
                new.iter().map(|(_, since)| *since + self.settling).min().unwrap_or(now + self.settling)
            };
            tokio::select! {
                () = heard => {}
                () = tokio::time::sleep_until(settled) => {}
            }
        }
    }

    /// The new connection `id` to `address` has heard back from the app, or has gone.
    fn heard_back(&self, address: &str, id: u64) {
        {
            let mut addresses = self.lock();
            if let Some(new) = addresses.get_mut(address) {
                new.retain(|(was, _)| *was != id);
                if new.is_empty() {
                    addresses.remove(address);
                }
            }
        }
        self.heard.notify_waiters();
    }
}

/// A connection counted as new until dropped.
struct Opening {
    openings: Arc<Openings>,
    address: String,
    id: u64,
}

impl Drop for Opening {
    fn drop(&mut self) {
        self.openings.heard_back(&self.address, self.id);
    }
}

/// Connects to an app as [`HttpConnector`] does, opening no more new connections to one address than [`AT_ONCE`].
#[derive(Clone)]
pub(crate) struct Paced {
    http: HttpConnector,
    openings: Arc<Openings>,
}

impl Paced {
    pub(crate) fn new(http: HttpConnector) -> Self {
        Self { http, openings: Arc::default() }
    }
}

type BoxError = Box<dyn std::error::Error + Send + Sync>;

impl tower::Service<Uri> for Paced {
    type Response = Opened;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<Opened, BoxError>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        let (http, openings) = (self.http.clone(), Arc::clone(&self.openings));
        Box::pin(async move {
            let address = uri.authority().map_or_else(String::new, ToString::to_string);
            let opening = openings.open(&address).await;
            let io = tower::ServiceExt::oneshot(http, uri).await?;
            Ok(Opened { io, opening: Some(opening), at: Instant::now() })
        })
    }
}

/// A connection to an app, counted as new until the app first answers on it, or it ends; and when it was opened, so a
/// request it fails is known to have found it kept ([`crate::again`]).
pub(crate) struct Opened {
    io: TokioIo<TcpStream>,
    opening: Option<Opening>,
    at: Instant,
}

impl Connection for Opened {
    fn connected(&self) -> Connected {
        self.io.connected().extra(crate::again::OpenedAt(self.at))
    }
}

impl Read for Opened {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: ReadBufCursor<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let read = Pin::new(&mut this.io).poll_read(cx, buf);
        if read.is_ready() {
            // Something came back, the end or an error: either way the app has taken it, or never will.
            this.opening = None;
        }
        read
    }
}

impl Write for Opened {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().io).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_shutdown(cx)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().io).poll_write_vectored(cx, bufs)
    }
}

#[cfg(test)]
#[path = "opening_tests.rs"]
mod tests;
