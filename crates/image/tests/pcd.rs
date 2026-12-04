use crunch_core::Format;
use crunch_image::convert;
use image::{RgbImage, load_from_memory};

const SECTOR: usize = 0x800;
const BASE: usize = 0x30000;
const WIDTH: usize = 768;
const HEIGHT: usize = 512;

fn photo_cd(orientation: u8, color: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
    let mut data = vec![0u8; BASE];
    data[SECTOR..SECTOR + 7].copy_from_slice(b"PCD_IPI");
    data[0x0e02] = orientation;
    for pair in 0..HEIGHT / 2 {
        for row in [2 * pair, 2 * pair + 1] {
            data.extend((0..WIDTH).map(|x| color(x, row)[0]));
        }
        data.extend((0..WIDTH / 2).map(|x| color(2 * x, 2 * pair)[1]));
        data.extend((0..WIDTH / 2).map(|x| color(2 * x, 2 * pair)[2]));
    }
    data
}

fn decode(input: &[u8]) -> Option<RgbImage> {
    convert(input, Format::Pcd, Format::Png)
        .ok()
        .and_then(|png| load_from_memory(&png).ok())
        .map(|image| image.to_rgb8())
}

fn expected(y: f64, c1: f64, c2: f64) -> [u8; 3] {
    let luma = 1.3584 * y;
    let (c1, c2) = (c1 - 156.0, c2 - 137.0);
    [
        luma + 1.8215 * c2,
        luma - 0.430_272_6 * c1 - 0.927_143_5 * c2,
        luma + 2.2179 * c1,
    ]
    .map(|value| {
        format!("{:.0}", value.clamp(0.0, 255.0))
            .parse()
            .unwrap_or(0)
    })
}

#[test]
fn base_image_converts_photo_ycc() {
    let image = decode(&photo_cd(0, |x, _| match x {
        0..256 => [128, 156, 137],
        256..512 => [100, 120, 180],
        _ => [20, 200, 100],
    }));
    let image = image.as_ref();
    assert_eq!(image.map(RgbImage::dimensions), Some((768, 512)));
    for (x, ycc) in [
        (100, [128.0, 156.0, 137.0]),
        (400, [100.0, 120.0, 180.0]),
        (600, [20.0, 200.0, 100.0]),
    ] {
        let pixel = image.map(|image| image.get_pixel(x, 300).0);
        let wanted = expected(ycc[0], ycc[1], ycc[2]);
        let close =
            pixel.is_some_and(|pixel| pixel.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 1));
        assert!(close, "{x}: {pixel:?} vs {wanted:?}");
    }
}

#[test]
fn portrait_flag_rotates_the_image() {
    let marked = |orientation| {
        decode(&photo_cd(orientation, |x, y| {
            if x < 16 && y < 16 {
                [255, 156, 137]
            } else {
                [0, 156, 137]
            }
        }))
    };
    let bright = |image: &RgbImage, x: u32, y: u32| image.get_pixel(x, y).0[0] > 200;
    let left = marked(1);
    assert!(
        left.as_ref()
            .is_some_and(|image| image.dimensions() == (512, 768) && bright(image, 3, 764))
    );
    let right = marked(3);
    assert!(
        right
            .as_ref()
            .is_some_and(|image| image.dimensions() == (512, 768) && bright(image, 508, 3))
    );
    let upside = marked(2);
    assert!(upside.as_ref().is_some_and(|image| bright(image, 764, 508)));
}

#[test]
fn truncated_packs_are_rejected() {
    let mut data = photo_cd(0, |_, _| [0, 156, 137]);
    data.truncate(BASE + 1000);
    assert!(convert(&data, Format::Pcd, Format::Png).is_err());
    assert!(convert(&[0; 4096], Format::Pcd, Format::Png).is_err());
}
