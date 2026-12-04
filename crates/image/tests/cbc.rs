use std::io::Cursor;

use crunch_core::Format;
use crunch_image::convert;
use flate2::Crc;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage, load_from_memory};

fn png(side: u32) -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    let picture = DynamicImage::from(RgbImage::from_pixel(
        side,
        side,
        Rgb([u8::try_from(side).unwrap_or(0), 0, 0]),
    ));
    let _ = picture.write_to(&mut output, ImageFormat::Png);
    output.into_inner()
}

fn stored_zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    let mut directory = Vec::new();
    for (name, data) in files {
        let mut crc = Crc::new();
        crc.update(data);
        let size = u32::try_from(data.len()).unwrap_or(0).to_le_bytes();
        let name_length = u16::try_from(name.len()).unwrap_or(0).to_le_bytes();
        let offset = u32::try_from(body.len()).unwrap_or(0).to_le_bytes();
        let common = [
            &[20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0][..],
            &crc.sum().to_le_bytes(),
            &size,
            &size,
            &name_length,
            &[0, 0],
        ]
        .concat();
        body.extend([&[0x50, 0x4b, 3, 4][..], &common, name.as_bytes(), data].concat());
        directory.extend(
            [
                &[0x50, 0x4b, 1, 2, 20, 0][..],
                &common,
                &[0; 6],
                &[0; 4],
                &offset,
                name.as_bytes(),
            ]
            .concat(),
        );
    }
    let count = u16::try_from(files.len()).unwrap_or(0).to_le_bytes();
    let directory_size = u32::try_from(directory.len()).unwrap_or(0).to_le_bytes();
    let directory_offset = u32::try_from(body.len()).unwrap_or(0).to_le_bytes();
    [
        body,
        directory,
        [
            &[0x50, 0x4b, 5, 6, 0, 0, 0, 0][..],
            &count,
            &count,
            &directory_size,
            &directory_offset,
            &[0, 0],
        ]
        .concat(),
    ]
    .concat()
}

fn collection(order: Option<&str>) -> Vec<u8> {
    let first = stored_zip(&[("01.png", png(10)), ("02.png", png(11))]);
    let second = stored_zip(&[("cover.png", png(20))]);
    let mut files = vec![("first.cbz", first), ("second.cbz", second)];
    if let Some(order) = order {
        files.push(("comics.txt", order.as_bytes().to_vec()));
    }
    stored_zip(&files)
}

fn cover_side(input: &[u8]) -> Option<u32> {
    convert(input, Format::Cbc, Format::Png)
        .ok()
        .and_then(|png| load_from_memory(&png).ok())
        .map(|image| image.width())
}

#[test]
fn collections_follow_name_order_without_a_list() {
    assert_eq!(cover_side(&collection(None)), Some(10));
}

#[test]
fn collections_follow_comics_txt() {
    assert_eq!(
        cover_side(&collection(Some("second.cbz:Second\nfirst.cbz:First\n"))),
        Some(20)
    );
}

#[test]
fn collections_become_one_pdf_with_every_page() {
    let pdf = convert(&collection(None), Format::Cbc, Format::Pdf).unwrap_or_default();
    let pages = pdf
        .windows(12)
        .filter(|window| window.starts_with(b"/Type /Page") && window[11] != b's')
        .count();
    assert_eq!(pages, 3);
}
