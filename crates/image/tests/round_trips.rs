use std::io::Cursor;

use crunch_core::Format;
use crunch_image::convert;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};

fn sample() -> Vec<u8> {
    let picture = RgbImage::from_fn(64, 48, |x, y| {
        Rgb([
            u8::try_from(x * 4).unwrap_or(0),
            u8::try_from(y * 5).unwrap_or(0),
            128,
        ])
    });
    let mut png = Cursor::new(Vec::new());
    DynamicImage::from(picture)
        .write_to(&mut png, ImageFormat::Png)
        .map(|()| png.into_inner())
        .unwrap_or_default()
}

fn size_after(through: Format) -> Option<(u32, u32)> {
    convert(&sample(), Format::Png, through)
        .and_then(|bytes| convert(&bytes, through, Format::Png))
        .ok()
        .and_then(|png| image::load_from_memory(&png).ok())
        .map(|picture| (picture.width(), picture.height()))
}

#[test]
fn raster_formats_keep_the_size() {
    for format in [
        Format::Jpeg,
        Format::Gif,
        Format::Bmp,
        Format::Ico,
        Format::Tga,
        Format::Tiff,
        Format::Webp,
        Format::Ppm,
        Format::Qoi,
        Format::Hdr,
        Format::Exr,
        Format::Farbfeld,
        Format::Pcx,
    ] {
        assert_eq!(size_after(format), Some((64, 48)), "{format}");
    }
}

#[test]
fn apple_icons_use_a_standard_size() {
    assert_eq!(size_after(Format::Icns), Some((512, 512)));
}

#[test]
fn pdf_pages_render_back_to_pixels() {
    assert_eq!(size_after(Format::Pdf), Some((96, 72)));
}

#[test]
fn tracing_makes_svg() {
    let svg = convert(&sample(), Format::Png, Format::Svg)
        .map(|svg| String::from_utf8_lossy(&svg).into_owned());
    assert!(svg.is_ok_and(|svg| svg.contains("<svg") && svg.contains("<path")));
}
