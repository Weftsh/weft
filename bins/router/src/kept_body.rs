//! A call kept so that it can be sent again, while another router has not begun to read its body (decision 0167). The
//! sending router says `Expect: 100-continue`, and the calling app's body stays unread until the other router answers
//! `100 Continue`, which hyper's server does by itself when the request's body is first read, and never for a request
//! it answers without reading it. So an answer that comes with no `100` before it leaves the whole call here. A router
//! of any release answers so. The body is never gathered: it is with the sending router, or on its way.

use std::io::ErrorKind;
use std::os::fd::{AsFd, OwnedFd};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, ready};

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, header, request};
use axum::response::Response;
use http_body_util::BodyExt;
use hyper::body::{Frame, SizeHint};
use tokio::io::Interest;
use tokio::net::TcpStream;
use tokio::sync::oneshot;

/// A call sent to another router, as it is to be sent again.
pub(crate) struct Kept {
    parts: request::Parts,
    body: KeptBody,
}

enum KeptBody {
    /// The call has none.
    Empty,
    /// The calling app's, until whoever comes first takes it: the other router's `100 Continue`, or its answer.
    Waits(Arc<Mutex<Option<Waiting>>>),
}

/// A body nobody has read, and the way to the connection that waits for it, which ends once that way is dropped.
struct Waiting {
    body: Body,
    goes: oneshot::Sender<Body>,
}

impl Waiting {
    fn go(self) {
        // Nobody waits for it once the connection has ended: the calling app is answered that.
        let _ended = self.goes.send(self.body);
    }
}

impl Kept {
    /// `request` as it is to be sent, its body kept here until the other router begins to read it.
    pub(crate) fn of(request: Request) -> (Request, Self) {
        let (parts, body) = request.into_parts();
        let kept = parts.clone();
        if body.is_end_stream() {
            return (Request::from_parts(parts, body), Self { parts: kept, body: KeptBody::Empty });
        }
        let (goes, comes) = oneshot::channel();
        let held = HeldBack { hint: body.size_hint(), body: None, comes };
        let waits = Arc::new(Mutex::new(Some(Waiting { body, goes })));
        let mut request = Request::from_parts(parts, Body::new(held));
        request.headers_mut().insert(header::EXPECT, HeaderValue::from_static("100-continue"));
        let asked_for = Arc::clone(&waits);
        hyper::ext::on_informational(&mut request, move |said| {
            if said.status() == StatusCode::CONTINUE
                && let Some(waiting) = take(&asked_for)
            {
                waiting.go();
            }
        });
        (request, Self { parts: kept, body: KeptBody::Waits(waits) })
    }

    /// The whole call again, once the other router's `answer` has come: none when that router had begun to read its
    /// body, or the connection has switched to a WebSocket. It says that the call is whole, not that no app had it:
    /// that is for the answer to say.
    pub(crate) fn back(self, answer: Response) -> (Response, Option<Request>) {
        let switched = answer.status() == StatusCode::SWITCHING_PROTOCOLS;
        let waits = match self.body {
            KeptBody::Empty if switched => return (answer, None),
            KeptBody::Empty => return (answer, Some(Request::from_parts(self.parts, Body::empty()))),
            KeptBody::Waits(waits) => waits,
        };
        let Some(waiting) = take(&waits) else { return (answer, None) };
        if switched {
            waiting.go();
            return (answer, None);
        }
        let Waiting { body, goes } = waiting;
        // The answer comes over the connection that still waits for the body: it ends with the answer, not before.
        let answer = answer.map(|answer| {
            Body::new(answer.map_frame(move |frame| {
                let _until_answered = &goes;
                frame
            }))
        });
        (answer, Some(Request::from_parts(self.parts, body)))
    }
}

fn take(waits: &Mutex<Option<Waiting>>) -> Option<Waiting> {
    waits.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// What the connection to the other router is given for a body: nothing until the body comes, then the body itself. An
/// error when it never does, as an end would tell the other router that this was all of it.
struct HeldBack {
    hint: SizeHint,
    body: Option<Body>,
    comes: oneshot::Receiver<Body>,
}

impl HttpBody for HeldBack {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        if self.body.is_none() {
            match ready!(Pin::new(&mut self.comes).poll(cx)) {
                Ok(body) => self.body = Some(body),
                Err(never) => return Poll::Ready(Some(Err(axum::Error::new(never)))),
            }
        }
        self.body.as_mut().map_or(Poll::Ready(None), |body| Pin::new(body).poll_frame(cx))
    }

    fn is_end_stream(&self) -> bool {
        self.body.as_ref().is_some_and(HttpBody::is_end_stream)
    }

    fn size_hint(&self) -> SizeHint {
        self.body.as_ref().map_or_else(|| self.hint, HttpBody::size_hint)
    }
}

/// The connection an app made a call on, watched for the app closing it: hyper reads nothing from it while the call's
/// body waits, so it does not see the app go away then.
#[derive(Debug, Clone)]
pub(crate) struct CalledOn(Arc<OwnedFd>);

impl CalledOn {
    /// None when the process has no file descriptor left for it: such a call ends when the other router answers it.
    pub(crate) fn new(stream: &TcpStream) -> Option<Self> {
        Some(Self(Arc::new(stream.as_fd().try_clone_to_owned().ok()?)))
    }

    /// Waits until the app has closed its side, reading nothing: never, where `on` is none or cannot be watched.
    pub(crate) async fn closed(on: Option<Self>) {
        let watched = on.and_then(|Self(socket)| {
            TcpStream::from_std(std::net::TcpStream::from(socket.try_clone().ok()?)).ok()
        });
        if let Some(socket) = watched {
            while let Ok(ready) = socket.ready(Interest::READABLE).await {
                if ready.is_read_closed() {
                    return;
                }
                // Bytes of the body, left where they are. Told that a read would wait, tokio wakes this for what comes
                // next: more of them, or the end.
                let _left = socket.try_io(Interest::READABLE, || Err::<(), _>(ErrorKind::WouldBlock.into()));
            }
        }
        std::future::pending::<()>().await;
    }
}

#[cfg(test)]
#[path = "kept_body_tests.rs"]
mod tests;
