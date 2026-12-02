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
