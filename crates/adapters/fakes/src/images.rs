//! An image optimiser for tests: it changes nothing but the format's marker, so a test can see which format
//! was asked for without real image work.

use weft_domain::{ImageFormat, RemoteUrl};
use weft_ports::{FetchError, ImageError, ImageFetcher, ImageOptimizer};

#[derive(Debug, Default, Clone, Copy)]
pub struct MarkingImages;

impl ImageOptimizer for MarkingImages {
    fn optimize(
        &self,
        source: &[u8],
        width: u32,
        _quality: u8,
        format: ImageFormat,
    ) -> Result<Vec<u8>, ImageError> {
        if ImageFormat::sniff(source).is_none() {
            return Err(ImageError::NotAnImage("not a PNG, JPEG or WebP".to_owned()));
        }
        let marker: &[u8] = match format {
            ImageFormat::Png => b"\x89PNG\r\n\x1a\n",
            ImageFormat::Jpeg => b"\xff\xd8\xff\xe0",
            ImageFormat::Webp => b"RIFF\0\0\0\0WEBP",
        };
        Ok([marker, format!(" width {width}").as_bytes()].concat())
    }
}

/// Remote images in memory: one host, `images.example.com`, whose paths answer what the test gave it. Like
/// the real fetcher it follows no redirect and refuses private addresses, here by their look alone.
#[derive(Debug, Clone, Default)]
pub struct FakeImageHost {
    answers: Vec<(String, u16, Vec<u8>)>,
}

impl FakeImageHost {
    pub const BASE: &'static str = "https://images.example.com";

    /// A host answering `path` with `status` and `body`.
    #[must_use]
    pub fn answering(mut self, path: &str, status: u16, body: &[u8]) -> Self {
        self.answers.push((path.to_owned(), status, body.to_vec()));
        self
    }
}

impl ImageFetcher for FakeImageHost {
    async fn fetch(&self, url: &RemoteUrl, limit: usize) -> Result<Vec<u8>, FetchError> {
        let shown = url.to_url();
        let private = ["10.", "127.", "169.254.", "192.168.", "localhost"];
        if private.iter().any(|p| url.host.starts_with(p)) {
            return Err(FetchError::Private(url.host.clone()));
        }
        if url.host != "images.example.com" {
            return Err(FetchError::Unreachable(shown, "no such host".to_owned()));
        }
        let (status, body) = self
            .answers
            .iter()
            .find(|(path, ..)| *path == url.path)
            .map_or((404, Vec::new()), |(_, status, body)| (*status, body.clone()));
        if status != 200 {
            return Err(FetchError::Status(shown, status));
        }
        if body.len() > limit {
            return Err(FetchError::TooLarge(shown, limit));
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::image_optimizer_contract!(MarkingImages);

    /// The fake answers as the contract's canned host does.
    fn canned_host() -> FakeImageHost {
        ["/ok.png", "/big", "/moved"].into_iter().fold(FakeImageHost::default(), |host, path| {
            let (status, _, body) = weft_testkit::image_fetcher::canned(path);
            host.answering(path, status, &body)
        })
    }

    weft_testkit::image_fetcher_contract!(((canned_host(), FakeImageHost::BASE.to_owned()), ()));
}
