//! An image optimiser for tests: it changes nothing but the format's marker, so a test can see which format
//! was asked for without real image work.

use weft_domain::ImageFormat;
use weft_ports::{ImageError, ImageOptimizer};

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

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::image_optimizer_contract!(MarkingImages);
}
