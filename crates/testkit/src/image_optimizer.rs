//! The `ImageOptimizer` contract: `weft_testkit::image_optimizer_contract!(make())`.

use weft_domain::ImageFormat;
use weft_ports::{ImageError, ImageOptimizer};

/// An 8 by 4 PNG: red on the left, blue on the right.
pub const TINY_PNG: [u8; 77] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00,
    0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x04, 0x08, 0x02, 0x00, 0x00, 0x00, 0x3c, 0xaf, 0xe9, 0xa7, 0x00,
    0x00, 0x00, 0x14, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0x00, 0x47, 0x48, 0xcc,
    0xff, 0x0c, 0xd4, 0x93, 0x00, 0x00, 0x3a, 0x7e, 0x1f, 0xe1, 0x08, 0x42, 0x42, 0x9e, 0x00, 0x00, 0x00,
    0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

pub async fn answers_in_the_format_asked(optimizer: &impl ImageOptimizer) {
    for format in [ImageFormat::Webp, ImageFormat::Jpeg, ImageFormat::Png] {
        let out = optimizer.optimize(&TINY_PNG, 4, 75, format).unwrap();
        assert_eq!(ImageFormat::sniff(&out), Some(format), "asked for {format:?}");
    }
}

pub async fn refuses_what_is_not_an_image(optimizer: &impl ImageOptimizer) {
    let refused = optimizer.optimize(b"<svg xmlns='http://www.w3.org/2000/svg'/>", 4, 75, ImageFormat::Png);
    assert!(matches!(refused, Err(ImageError::NotAnImage(_))), "{refused:?}");
}

#[macro_export]
macro_rules! image_optimizer_contract {
    ($make:expr) => {
        mod image_optimizer_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(image_optimizer; sync ($make, ());
                answers_in_the_format_asked,
                refuses_what_is_not_an_image);
        }
    };
}
