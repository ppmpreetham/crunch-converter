use std::fs::read;
use std::path::{Path, PathBuf};

use crunch_core::Format;
use crunch_image::convert;
use image::{RgbImage, load_from_memory};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn rgb(bytes: &[u8]) -> Option<RgbImage> {
    load_from_memory(bytes).ok().map(|image| image.to_rgb8())
}

fn difference(document: &str, reference: &str) -> Option<(u8, u32)> {
    let input = read(fixture(document)).ok()?;
    let decoded = rgb(&convert(&input, Format::Djvu, Format::Png).ok()?)?;
    let expected = rgb(&read(fixture(reference)).ok()?)?;
    if decoded.dimensions() != expected.dimensions() {
        return None;
    }
    let deltas = decoded
        .as_raw()
        .iter()
        .zip(expected.as_raw())
        .map(|(a, b)| a.abs_diff(*b));
    let (largest, over) = deltas.fold((0, 0), |(largest, over), delta| {
        (largest.max(delta), over + u32::from(delta > 2))
    });
    Some((largest, over))
}

#[test]
fn bilevel_pages_match_ddjvu() {
    for (document, reference) in [
        ("mask.djvu", "mask.png"),
        ("lossy.djvu", "lossy.png"),
        ("shared.djvu", "shared.png"),
    ] {
        assert_eq!(difference(document, reference), Some((0, 0)), "{document}");
    }
}

#[test]
fn wavelet_pages_match_ddjvu() {
    for (document, reference) in [
        ("photo.djvu", "photo.png"),
        ("gray.djvu", "gray.png"),
        ("compound.djvu", "compound.png"),
        ("palette.djvu", "palette.png"),
    ] {
        assert_eq!(difference(document, reference), Some((0, 0)), "{document}");
    }
}

#[test]
fn bundled_documents_become_multi_page_pdfs() {
    for (document, pages) in [("multi.djvu", 3), ("shared.djvu", 2)] {
        let pdf = read(fixture(document))
            .ok()
            .and_then(|input| convert(&input, Format::Djvu, Format::Pdf).ok())
            .unwrap_or_default();
        let count = pdf
            .windows(12)
            .filter(|window| window.starts_with(b"/Type /Page") && window[11] != b's')
            .count();
        assert_eq!(count, pages, "{document}");
    }
}

#[test]
fn damaged_documents_fail_without_panicking() {
    for document in ["compound.djvu", "multi.djvu", "shared.djvu", "palette.djvu"] {
        let input = read(fixture(document)).unwrap_or_default();
        for cut in (8..input.len()).step_by(7) {
            let _ = convert(&input[..cut], Format::Djvu, Format::Png);
            let mut flipped = input.clone();
            flipped[cut] ^= 0x5a;
            let _ = convert(&flipped, Format::Djvu, Format::Png);
        }
    }
}
