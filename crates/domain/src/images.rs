//! Optimising a deployment's images as Vercel's `/_vercel/image` does (decision 0022): which widths are
//! allowed, which quality, and which format a browser gets. The resizing itself is behind the
//! `ImageOptimizer` port.

use crate::deploy_spec::ImageSettings;

/// The formats Weft reads and writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    Webp,
    Jpeg,
    Png,
}

impl ImageFormat {
    pub const fn content_type(self) -> &'static str {
        match self {
            Self::Webp => "image/webp",
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Webp => "webp",
            Self::Jpeg => "jpg",
            Self::Png => "png",
        }
    }

    /// The format `bytes` are in, by their first bytes; `None` for anything else (SVG, GIF), which is served
    /// as it is.
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.get(..4) == Some(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            Some(Self::Webp)
        } else {
            None
        }
    }
}

/// Vercel's widths when a deployment names none.
pub const DEFAULT_SIZES: [u32; 8] = [640, 750, 828, 1080, 1200, 1920, 2048, 3840];

/// Vercel's quality when a request names none.
pub const DEFAULT_QUALITY: u8 = 75;

/// What one request asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRequest {
    /// The image's path in the deployment.
    pub path: String,
    pub width: u32,
    pub quality: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImageRequestError {
    #[error("url is required, as a path in this deployment: /_vercel/image?url=/photo.png&w=640&q=75")]
    NoUrl,
    #[error("remote images are not optimised yet: only paths in this deployment")]
    Remote,
    #[error("w must be one of this deployment's image sizes: {0}")]
    Width(String),
    #[error("q must be a quality from 1 to 100")]
    Quality,
}

/// The request in `url`, `w` and `q`, if `settings` allow it.
pub fn image_request(
    settings: &ImageSettings,
    url: Option<&str>,
    width: Option<&str>,
    quality: Option<&str>,
) -> Result<ImageRequest, ImageRequestError> {
    let url = url.filter(|u| !u.is_empty()).ok_or(ImageRequestError::NoUrl)?;
    if url.starts_with("//") || url.contains("://") {
        return Err(ImageRequestError::Remote);
    }
    if !url.starts_with('/') {
        return Err(ImageRequestError::NoUrl);
    }
    let sizes: &[u32] = if settings.sizes.is_empty() { &DEFAULT_SIZES } else { &settings.sizes };
    let listed = || sizes.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
    let width = width.and_then(|w| w.parse::<u32>().ok()).filter(|w| sizes.contains(w));
    let width = width.ok_or_else(|| ImageRequestError::Width(listed()))?;
    let quality = match quality {
        None | Some("") => DEFAULT_QUALITY,
        Some(q) => {
            q.parse::<u8>().ok().filter(|q| (1..=100).contains(q)).ok_or(ImageRequestError::Quality)?
        }
    };
    let path = url.split(['?', '#']).next().unwrap_or(url).to_owned();
    Ok(ImageRequest { path, width, quality })
}

/// The format to answer in: WebP when the deployment allows it and the browser takes it, the image's own
/// format otherwise.
pub fn answer_format(settings: &ImageSettings, accept: &str, source: ImageFormat) -> ImageFormat {
    let allows_webp = settings.formats.is_empty() || settings.formats.iter().any(|f| f == "image/webp");
    if allows_webp && accept.contains("image/webp") { ImageFormat::Webp } else { source }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(sizes: &[u32], formats: &[&str]) -> ImageSettings {
        ImageSettings {
            sizes: sizes.to_vec(),
            formats: formats.iter().map(|f| (*f).to_owned()).collect(),
            ..ImageSettings::default()
        }
    }

    #[test]
    fn takes_only_the_deployments_own_widths_and_paths() {
        let fine = image_request(&settings(&[256, 640], &[]), Some("/photo.png?v=2"), Some("640"), None);
        assert_eq!(fine, Ok(ImageRequest { path: "/photo.png".to_owned(), width: 640, quality: 75 }));
        let defaults = image_request(&settings(&[], &[]), Some("/a.jpg"), Some("1080"), Some("90"));
        assert_eq!(defaults.map(|r| (r.width, r.quality)), Ok((1080, 90)));
        assert!(matches!(
            image_request(&settings(&[256], &[]), Some("/a.png"), Some("300"), None),
            Err(ImageRequestError::Width(_))
        ));
        assert_eq!(
            image_request(&settings(&[], &[]), Some("https://evil.test/a.png"), Some("640"), None),
            Err(ImageRequestError::Remote)
        );
        assert_eq!(
            image_request(&settings(&[], &[]), Some("//evil.test/a.png"), Some("640"), None),
            Err(ImageRequestError::Remote)
        );
        assert_eq!(
            image_request(&settings(&[], &[]), Some("/a.png"), Some("640"), Some("0")),
            Err(ImageRequestError::Quality)
        );
        assert_eq!(
            image_request(&settings(&[], &[]), None, Some("640"), None),
            Err(ImageRequestError::NoUrl)
        );
    }

    #[test]
    fn answers_in_webp_only_to_a_browser_that_takes_it() {
        let both = settings(&[], &["image/webp"]);
        assert_eq!(answer_format(&both, "image/avif,image/webp,*/*", ImageFormat::Jpeg), ImageFormat::Webp);
        assert_eq!(answer_format(&both, "image/png,*/*", ImageFormat::Jpeg), ImageFormat::Jpeg);
        let none = settings(&[], &["image/avif"]);
        assert_eq!(answer_format(&none, "image/webp", ImageFormat::Png), ImageFormat::Png);
    }

    #[test]
    fn knows_an_image_by_its_first_bytes() {
        assert_eq!(ImageFormat::sniff(b"\x89PNG\r\n\x1a\n"), Some(ImageFormat::Png));
        assert_eq!(ImageFormat::sniff(b"\xff\xd8\xff\xe0"), Some(ImageFormat::Jpeg));
        assert_eq!(ImageFormat::sniff(b"RIFF\0\0\0\0WEBPVP8L"), Some(ImageFormat::Webp));
        assert_eq!(ImageFormat::sniff(b"<svg"), None);
    }
}
