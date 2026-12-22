//! `ImageOptimizer` over the image crate (decision 0022): decode PNG, JPEG or WebP, shrink to the width asked
//! (never grow), keep the proportions, and encode as asked. WebP is written lossless, as the crate writes it;
//! JPEG takes the quality.

use std::io::Cursor;
use std::sync::{Mutex, MutexGuard, PoisonError};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageReader};
use weft_domain::ImageFormat;
use weft_ports::{ImageError, ImageOptimizer};

/// The largest image it reads, in pixels: a 100-megapixel photo, so a crafted file cannot take the memory.
const MOST_PIXELS: u64 = 100_000_000;

/// Images of more pixels than this are made one at a time: the largest takes close to a gigabyte while it is made
/// smaller, which a server may have once and not for every caller at once.
const LARGE_PIXELS: u64 = 25_000_000;

/// Held while a large image is made.
static LARGE: Mutex<()> = Mutex::new(());

#[derive(Debug, Default, Clone, Copy)]
pub struct RasterImages;

fn failed(error: impl std::fmt::Display) -> ImageError {
    ImageError::Failed(error.to_string())
}

/// The turn an image of `pixels` waits for, if it is a large one.
fn alone(pixels: u64) -> Option<MutexGuard<'static, ()>> {
    (pixels > LARGE_PIXELS).then(|| LARGE.lock().unwrap_or_else(PoisonError::into_inner))
}

/// `source` decoded, and the turn a large one holds until it is let go.
fn decode(source: &[u8]) -> Result<(DynamicImage, Option<MutexGuard<'static, ()>>), ImageError> {
    if ImageFormat::sniff(source).is_none() {
        return Err(ImageError::NotAnImage("not a PNG, JPEG or WebP".to_owned()));
    }
    let reader = ImageReader::new(Cursor::new(source)).with_guessed_format().map_err(failed)?;
    let (width, height) = reader.into_dimensions().map_err(|e| ImageError::NotAnImage(e.to_string()))?;
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MOST_PIXELS {
        return Err(ImageError::NotAnImage(format!("{width}x{height} is larger than Weft optimises")));
    }
    let reader = ImageReader::new(Cursor::new(source)).with_guessed_format().map_err(failed)?;
    let turn = alone(pixels);
    Ok((reader.decode().map_err(|e| ImageError::NotAnImage(e.to_string()))?, turn))
}

impl ImageOptimizer for RasterImages {
    fn optimize(
        &self,
        source: &[u8],
        width: u32,
        quality: u8,
        format: ImageFormat,
    ) -> Result<Vec<u8>, ImageError> {
        let (image, _turn) = decode(source)?;
        let image = if image.width() > width {
            let height =
                (u64::from(image.height()) * u64::from(width) / u64::from(image.width().max(1))).max(1);
            image.resize_exact(width, u32::try_from(height).unwrap_or(u32::MAX), FilterType::Lanczos3)
        } else {
            image
        };
        let mut out = Vec::new();
        match format {
            ImageFormat::Jpeg => {
                // JPEG has no alpha: drop it.
                let rgb = DynamicImage::ImageRgb8(image.to_rgb8());
                rgb.write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100)))
                    .map_err(failed)?;
            }
            ImageFormat::Png => image.write_with_encoder(PngEncoder::new(&mut out)).map_err(failed)?,
            ImageFormat::Webp => {
                let rgba = DynamicImage::ImageRgba8(image.to_rgba8());
                rgba.write_with_encoder(WebPEncoder::new_lossless(&mut out)).map_err(failed)?;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::image_optimizer::TINY_PNG;

    use super::*;

    weft_testkit::image_optimizer_contract!(RasterImages);

    fn size(bytes: &[u8]) -> (u32, u32) {
        let image = ImageReader::new(Cursor::new(bytes)).with_guessed_format().unwrap().decode().unwrap();
        (image.width(), image.height())
    }

    #[test]
    fn shrinks_to_the_width_keeping_the_proportions_and_never_grows() {
        let half = RasterImages.optimize(&TINY_PNG, 4, 75, ImageFormat::Png).unwrap();
        assert_eq!(size(&half), (4, 2));
        let same = RasterImages.optimize(&TINY_PNG, 640, 75, ImageFormat::Webp).unwrap();
        assert_eq!(size(&same), (8, 4), "a small image is not made larger");
    }

    #[test]
    fn makes_large_images_one_at_a_time_and_others_beside_them() {
        let turn = alone(LARGE_PIXELS + 1);
        assert!(turn.is_some() && LARGE.try_lock().is_err(), "a second large one waits");
        assert!(alone(LARGE_PIXELS).is_none(), "an ordinary photo does not");
        assert!(RasterImages.optimize(&TINY_PNG, 4, 75, ImageFormat::Png).is_ok());
        drop(turn);
        assert!(LARGE.try_lock().is_ok());
    }

    #[test]
    fn keeps_the_picture() {
        let out = RasterImages.optimize(&TINY_PNG, 8, 75, ImageFormat::Webp).unwrap();
        let image =
            ImageReader::new(Cursor::new(&out)).with_guessed_format().unwrap().decode().unwrap().to_rgb8();
        assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0], "red on the left");
        assert_eq!(image.get_pixel(7, 3).0, [0, 0, 255], "blue on the right");
    }
}
