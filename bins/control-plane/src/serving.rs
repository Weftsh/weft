//! Serving the API's connections with a limit on each thing a caller could make the control plane wait for: a
//! request's head, the next piece of its body, and an answer it does not read. Without them, a caller that opens
//! connections and sends nothing holds every file descriptor the process has, and agents, people and Postgres get
//! none. Work the control plane itself does before it answers has no limit here: a claim is held for as long as the
//! server asked (decision 0043).

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes, HttpBody};
use axum::extract::ConnectInfo;
use hyper::body::{Frame, Incoming, SizeHint};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, watch};
use tokio::time::{Instant, Sleep};
use tower::ServiceExt;

use crate::changes::Changes;

/// How long a connection has for its first request's head, from the moment it is taken.
const FIRST_HEAD: Duration = Duration::from_secs(30);
/// How long it has for each later head, idle time between requests included. Longer than a proxy in front keeps a
/// connection it is not using (Caddy's two minutes), so the proxy lets go of it first and never sends a request into
/// its closing.
const NEXT_HEAD: Duration = Duration::from_secs(150);
/// How long a body has for its next piece, from the moment it is asked for, and the start a slow body is given.
const PIECE: Duration = Duration::from_secs(30);
/// The least a body arrives at past that start, in bytes a second, which a phone on a poor line keeps up with.
const PACE: u64 = 8 * 1024;
/// How long some of an answer may wait to be read.
const UNREAD: Duration = Duration::from_secs(60);

/// The most files the process may have open, each connection one: what Weft's units ask of systemd (decision 0204).
const OPEN_FILES: u64 = 65_536;

/// Raises how many files this process may have open to what its server allows it, up to [`OPEN_FILES`], where the
/// unit that started it left systemd's own 1,024: one written before Weft's units asked for more, or by hand.
pub fn raise_open_files() {
    use rustix::process::{Resource, getrlimit, setrlimit};
    let mut limit = getrlimit(Resource::Nofile);
    let most = limit.maximum.map_or(OPEN_FILES, |hard| hard.min(OPEN_FILES));
    if limit.current.is_some_and(|now| now < most) {
        limit.current = Some(most);
        if let Err(error) = setrlimit(Resource::Nofile, limit) {
            tracing::warn!(%error, "this process may have few connections open: raising its limit failed");
        }
    }
}

/// Serves `app` on `listener` until `stopping` ends, and returns once every caller has its answer and the other control
/// planes were told of what those changed (`changes`): the process ends after that, and a change still untold would be
/// lost with it.
pub async fn serve_until_told(
    listener: TcpListener,
    app: Router,
    stopping: impl Future<Output = ()>,
    changes: &Changes,
) {
    serve(listener, app, stopping).await;
    changes.all_told().await;
}

/// Serves `app` on `listener` until `stopping` ends, then lets the listener go, answers what is in flight and returns
/// once every connection has closed.
async fn serve(listener: TcpListener, app: Router, stopping: impl Future<Output = ()>) {
    let (stop, stopped) = watch::channel(false);
    let mut connections = tokio::task::JoinSet::new();
    let mut stopping = std::pin::pin!(stopping);
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = &mut stopping => break,
        };
        while connections.try_join_next().is_some() {}
        let Some((stream, peer)) = taken(accepted).await else { continue };
        connections.spawn(connection(stream, peer, app.clone(), stopped.clone()));
    }
    drop(listener);
    stop.send_replace(true);
    while connections.join_next().await.is_some() {}
}

/// A connection accepted, or none: a caller gone before it was taken is passed over, and anything else (out of file
/// descriptors, say) is waited out for a moment rather than tried again at once.
async fn taken(accepted: std::io::Result<(TcpStream, SocketAddr)>) -> Option<(TcpStream, SocketAddr)> {
    use std::io::ErrorKind::{ConnectionAborted, ConnectionReset};
    match accepted {
        Ok((stream, peer)) => {
            // An answer is its head and then its body: with Nagle's algorithm the body would wait on the head's
            // acknowledgement. A connection that refuses is only slower.
            let _slower = stream.set_nodelay(true);
            Some((stream, peer))
        }
        Err(error) if matches!(error.kind(), ConnectionAborted | ConnectionReset) => None,
        Err(error) => {
            tracing::error!(%error, "weft control plane cannot take a connection");
            tokio::time::sleep(Duration::from_secs(1)).await;
            None
        }
    }
}

/// Serves one caller's connection until it closes, keeps the control plane waiting too long, or the control plane
/// stops, when it closes once its request is answered.
async fn connection<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
    stream: S,
    peer: SocketAddr,
    app: Router,
    mut stopped: watch::Receiver<bool>,
) {
    let asked = Arc::new(Notify::new());
    let service = {
        let asked = Arc::clone(&asked);
        hyper::service::service_fn(move |mut request: hyper::Request<Incoming>| {
            asked.notify_one();
            request.extensions_mut().insert(ConnectInfo(peer));
            app.clone().oneshot(request.map(|body| Body::new(Paced::new(body))))
        })
    };
    // hyper holds a head to its limit only with a timer to measure it by.
    let connection = hyper::server::conn::http1::Builder::new()
        .timer(hyper_util::rt::TokioTimer::new())
        .header_read_timeout(NEXT_HEAD)
        .serve_connection(TokioIo::new(Attended::new(stream)), service);
    let mut connection = std::pin::pin!(connection);
    // A caller who goes away mid-request is no error of the control plane's, nor is one let go of.
    tokio::select! {
        _closed = connection.as_mut() => return,
        () = never_asked(&asked, FIRST_HEAD) => return,
        _ = stopped.wait_for(|stopped| *stopped) => {}
    }
    connection.as_mut().graceful_shutdown();
    let _closed = connection.await;
}

/// Ends once a connection has been asked nothing for `within`; never for one that has.
async fn never_asked(asked: &Notify, within: Duration) {
    if tokio::time::timeout(within, asked.notified()).await.is_ok() {
        std::future::pending::<()>().await;
    }
}

/// A request's body, which fails once its sender is slower than [`PIECE`] and [`PACE`]. The clock runs only while a
/// piece is waited for: a handler that is busy, or that makes an archive wait its turn, costs its sender none.
struct Paced<B> {
    body: B,
    /// What arrived so far, and how long was spent waiting for it.
    arrived: u64,
    waited: Duration,
    /// Since when a piece is waited for, and when the wait runs out.
    waiting: Option<(Instant, Pin<Box<Sleep>>)>,
}

impl<B> Paced<B> {
    fn new(body: B) -> Self {
        Self { body, arrived: 0, waited: Duration::ZERO, waiting: None }
    }

    /// How long the next piece may take: the least of a piece's own limit and what is left of the body's pace.
    fn allowed(&self) -> Duration {
        let earned = Duration::from_secs(self.arrived / PACE);
        PIECE.min((PIECE + earned).saturating_sub(self.waited))
    }
}

impl<B> HttpBody for Paced<B>
where
    B: HttpBody<Data = Bytes, Error: std::error::Error + Send + Sync + 'static> + Unpin,
{
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let this = &mut *self;
        if let Poll::Ready(frame) = Pin::new(&mut this.body).poll_frame(cx) {
            if let Some((since, _)) = this.waiting.take() {
                this.waited = this.waited.saturating_add(since.elapsed());
            }
            let bytes = frame.as_ref().and_then(|frame| frame.as_ref().ok()?.data_ref().map(Bytes::len));
            this.arrived = this.arrived.saturating_add(u64::try_from(bytes.unwrap_or(0)).unwrap_or(u64::MAX));
            return Poll::Ready(frame.map(|frame| frame.map_err(std::io::Error::other)));
        }
        let allowed = this.allowed();
        let (_, runs_out) =
            this.waiting.get_or_insert_with(|| (Instant::now(), Box::pin(tokio::time::sleep(allowed))));
        match runs_out.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(Some(Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "the request's body stopped arriving",
            )))),
            Poll::Pending => Poll::Pending,
        }
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// A connection whose writes fail once the caller has read nothing of what waits for it for [`UNREAD`], which
/// hyper has no limit for: an answer nobody reads holds its connection, and what the answer holds, no longer.
struct Attended<S> {
    stream: S,
    stuck: Option<Pin<Box<Sleep>>>,
}

impl<S: AsyncWrite + Unpin> Attended<S> {
    fn new(stream: S) -> Self {
        Self { stream, stuck: None }
    }

    fn write<T>(
        &mut self,
        cx: &mut Context<'_>,
        write: impl FnOnce(Pin<&mut S>, &mut Context<'_>) -> Poll<std::io::Result<T>>,
    ) -> Poll<std::io::Result<T>> {
        if let Poll::Ready(written) = write(Pin::new(&mut self.stream), cx) {
            self.stuck = None;
            return Poll::Ready(written);
        }
        let runs_out = self.stuck.get_or_insert_with(|| Box::pin(tokio::time::sleep(UNREAD)));
        runs_out.as_mut().poll(cx).map(|()| Err(std::io::ErrorKind::TimedOut.into()))
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Attended<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Attended<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.write(cx, |stream, cx| stream.poll_write(cx, buf))
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[std::io::IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        self.write(cx, |stream, cx| stream.poll_write_vectored(cx, bufs))
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.write(cx, |stream, cx| stream.poll_flush(cx))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.write(cx, |stream, cx| stream.poll_shutdown(cx))
    }
}

#[cfg(test)]
#[path = "serving_tests.rs"]
mod tests;
