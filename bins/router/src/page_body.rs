//! An answer read whole, up to the most its caller holds: a prerendered function's, to be kept (decision 0148), or an
//! image, to be made smaller (decision 0022). A larger one is sent on as it comes, what was read of it first.

use std::pin::Pin;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::HeaderValue;
use http_body_util::BodyExt;
use hyper::body::Frame;

/// What reading an answer's body found.
pub(crate) enum Read {
    /// All of it, no larger than was asked for.
    Whole(Vec<u8>),
    /// Larger: the body to send on, whole.
    Larger(Body),
    /// It stopped part way.
    CutOff,
}

/// Reads `body`, whose `Content-Length` is `length` if it said one, up to `most` bytes of it.
pub(crate) async fn read(length: Option<&HeaderValue>, mut body: Body, most: usize) -> Read {
    let said = length.and_then(|length| length.to_str().ok()?.parse::<usize>().ok());
    if said.is_some_and(|said| said > most) {
        return Read::Larger(body);
    }
    let mut read = Vec::new();
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else { return Read::CutOff };
        // Trailers are not kept: a page has none.
        let Ok(data) = frame.into_data() else { continue };
        read.extend_from_slice(&data);
        if read.len() > most {
            return Read::Larger(Body::new(Prefixed { first: Some(Bytes::from(read)), rest: body }));
        }
    }
    Read::Whole(read)
}

/// `rest`, after what was read of it.
struct Prefixed {
    first: Option<Bytes>,
    rest: Body,
}

impl hyper::body::Body for Prefixed {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let this = self.get_mut();
        if let Some(first) = this.first.take() {
            return Poll::Ready(Some(Ok(Frame::data(first))));
        }
        Pin::new(&mut this.rest).poll_frame(cx)
    }
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::HeaderValue;

    use super::{Read, read};
    use crate::page_cache::LARGEST;

    #[tokio::test]
    async fn reads_an_answer_whole() {
        let Read::Whole(body) = read(None, Body::from("<h1>Hi</h1>"), LARGEST).await else {
            panic!("not whole")
        };
        assert_eq!(body, b"<h1>Hi</h1>");
    }

    #[tokio::test]
    async fn sends_on_a_larger_answer_whole() {
        let large = vec![b'a'; LARGEST + 10];
        let Read::Larger(body) = read(None, Body::from(large.clone()), LARGEST).await else { panic!("kept") };
        let sent = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        assert_eq!(sent.len(), large.len(), "what was read is sent first, then the rest");
        let said = HeaderValue::from(LARGEST + 1);
        assert!(
            matches!(read(Some(&said), Body::from("short"), LARGEST).await, Read::Larger(_)),
            "by its length alone"
        );
    }
}
