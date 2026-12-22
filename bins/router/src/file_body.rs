//! A build's file sent as it is read: a piece at a time, as fast as its visitor takes it. A visitor who reads slowly,
//! or a thousand who ask at once, hold a piece each and never the file.

use std::fs::File;
use std::pin::Pin;
use std::task::{Context, Poll, ready};

use axum::body::Bytes;
use hyper::body::{Body, Frame, SizeHint};
use tokio::io::{AsyncRead, ReadBuf};

/// The most of a file read before it is sent on.
const PIECE: usize = 64 * 1024;

/// The first `len` bytes of an open file.
pub(crate) struct FileBody {
    file: tokio::fs::File,
    /// What its answer still owes: the `Content-Length` it promised, less what was sent.
    left: u64,
    piece: Vec<u8>,
}

impl FileBody {
    /// `file`, opened and found to hold `len` bytes.
    pub(crate) fn new(file: File, len: u64) -> Self {
        let piece = vec![0; usize::try_from(len).unwrap_or(PIECE).min(PIECE)];
        Self { file: tokio::fs::File::from_std(file), left: len, piece }
    }
}

impl Body for FileBody {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        let this = self.get_mut();
        // Never more than was promised: a file still being written to may have grown since it was measured.
        let owed = usize::try_from(this.left).unwrap_or(usize::MAX).min(this.piece.len());
        let Some(piece) = this.piece.get_mut(..owed).filter(|piece| !piece.is_empty()) else {
            return Poll::Ready(None);
        };
        let mut read = ReadBuf::new(piece);
        let done = ready!(Pin::new(&mut this.file).poll_read(cx, &mut read));
        let read = read.filled();
        // Cut short since it was measured: the answer breaks off, so nobody takes part of a file for all of it.
        let done = done.and_then(|()| match read.len() {
            0 => Err(std::io::ErrorKind::UnexpectedEof.into()),
            sent => Ok(sent),
        });
        this.left = done.as_ref().map_or(0, |sent| this.left - u64::try_from(*sent).unwrap_or(this.left));
        Poll::Ready(Some(done.map(|_| Frame::data(Bytes::copy_from_slice(read)))))
    }

    fn is_end_stream(&self) -> bool {
        self.left == 0
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.left)
    }
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt;
    use weft_testkit::TempDir;

    use super::*;

    async fn pieces(mut body: FileBody) -> Result<Vec<Bytes>, std::io::Error> {
        let mut pieces = Vec::new();
        while let Some(frame) = body.frame().await {
            pieces.push(frame?.into_data().unwrap());
        }
        Ok(pieces)
    }

    #[tokio::test]
    async fn sends_a_file_whole_and_in_order_a_piece_at_a_time() {
        let dir = TempDir::new("file-body");
        let path = dir.path().join("bundle.js");
        for len in [0, 1, PIECE - 1, PIECE, PIECE + 1, 3 * PIECE + 7] {
            let bytes: Vec<u8> = (0..len).map(|at| u8::try_from(at % 251).unwrap()).collect();
            std::fs::write(&path, &bytes).unwrap();
            let body = FileBody::new(File::open(&path).unwrap(), u64::try_from(len).unwrap());
            let sent = pieces(body).await.unwrap();
            assert!(sent.iter().all(|piece| piece.len() <= PIECE), "{len}: a piece too large");
            assert_eq!(sent.concat(), bytes, "{len}");
        }
    }

    #[tokio::test]
    async fn sends_what_was_promised_of_a_file_that_grew_and_breaks_off_one_cut_short() {
        let dir = TempDir::new("file-body-moved");
        let path = dir.path().join("page.html");
        std::fs::write(&path, "page and more").unwrap();
        assert_eq!(pieces(FileBody::new(File::open(&path).unwrap(), 4)).await.unwrap().concat(), b"page");
        let short = pieces(FileBody::new(File::open(&path).unwrap(), 100)).await;
        assert_eq!(short.unwrap_err().kind(), std::io::ErrorKind::UnexpectedEof);
    }
}
