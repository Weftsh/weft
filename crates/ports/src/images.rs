//! Resizing and re-encoding a deployment's images (decision 0022). CPU work with no I/O, so it is called
//! directly, on a blocking thread when the caller is async.

use weft_domain::ImageFormat;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImageError {
    #[error("not an image Weft can optimise: {0}")]
    NotAnImage(String),
    #[error("the image could not be written: {0}")]
    Failed(String),
}

/// Makes images smaller.
///
/// - `optimize` returns `source` at most `width` pixels wide, its proportions kept, never wider than it was,
///   encoded as `format` (at `quality`, 1 to 100, where the format has one).
/// - Bytes that are not a PNG, JPEG or WebP image are `NotAnImage`.
pub trait ImageOptimizer: Send + Sync {
    fn optimize(
        &self,
        source: &[u8],
        width: u32,
        quality: u8,
        format: ImageFormat,
    ) -> Result<Vec<u8>, ImageError>;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    #[error("{0} is a private or local address: remote images come from the internet only")]
    Private(String),
    #[error("{0} answered {1}")]
    Status(String, u16),
    #[error("the image at {0} is larger than {1} bytes")]
    TooLarge(String, usize),
    #[error("{0} could not be fetched: {1}")]
    Unreachable(String, String),
}

/// Fetches remote images for `/_vercel/image` (decision 0026).
///
/// - `fetch` returns the body of a GET of `url` when it answers 200 with at most `limit` bytes, within a time
///   limit; any other answer, a redirect included, is `Status`.
/// - It never connects to a private, loopback, link-local or shared address, whatever the URL's host is or
///   resolves to: `Private`, before anything is sent. So a deployment's patterns cannot reach the server's
///   own network, or a cloud's metadata service.
pub trait ImageFetcher: Send + Sync {
    fn fetch(
        &self,
        url: &weft_domain::RemoteUrl,
        limit: usize,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, FetchError>> + Send;
}
