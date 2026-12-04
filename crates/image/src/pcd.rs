use crunch_core::BoxError;
use image::imageops::{rotate90, rotate180, rotate270};
use image::{DynamicImage, Rgb, RgbImage};

const SECTOR: usize = 0x800;
const SIGNATURE: &[u8] = b"PCD";
const OVERVIEW: &[u8] = b"PCD_OPA";
const ORIENTATION: usize = 0x0e02;
const BASE_OFFSET: usize = 0x30000;
const WIDTH: usize = 768;
const HEIGHT: usize = 512;
const CHROMA_WIDTH: usize = WIDTH / 2;
const CHROMA_HEIGHT: usize = HEIGHT / 2;
const ROW_PAIR: usize = 2 * WIDTH + 2 * CHROMA_WIDTH;
const FIXED_SHIFT: u32 = 16;
const FIXED_HALF: i32 = 1 << (FIXED_SHIFT - 1);
const LUMA: i32 = 89_024;
const RED_FROM_C2: i32 = 119_374;
const GREEN_FROM_C1: i32 = 28_198;
const GREEN_FROM_C2: i32 = 60_761;
const BLUE_FROM_C1: i32 = 145_352;
const C1_ZERO: i32 = 156;
const C2_ZERO: i32 = 137;

pub fn photo_cd(input: &[u8]) -> Result<DynamicImage, BoxError> {
    if input.starts_with(OVERVIEW) {
        return Err("photo cd overview packs are not supported".into());
    }
    if input.get(SECTOR..SECTOR + SIGNATURE.len()) != Some(SIGNATURE) {
        return Err("the file is not a photo cd image pack".into());
    }
    let base = input
        .get(BASE_OFFSET..BASE_OFFSET + ROW_PAIR * CHROMA_HEIGHT)
        .ok_or("the photo cd base image is truncated")?;
    let mut luma = Vec::with_capacity(WIDTH * HEIGHT);
    let mut blue = Vec::with_capacity(CHROMA_WIDTH * CHROMA_HEIGHT);
    let mut red = Vec::with_capacity(CHROMA_WIDTH * CHROMA_HEIGHT);
    for pair in base.as_chunks::<ROW_PAIR>().0 {
        let (rows, chroma) = pair.split_at(2 * WIDTH);
        let (first, second) = chroma.split_at(CHROMA_WIDTH);
        luma.extend_from_slice(rows);
        blue.extend_from_slice(first);
        red.extend_from_slice(second);
    }
    let image = RgbImage::from_fn(u32::try_from(WIDTH)?, u32::try_from(HEIGHT)?, |x, y| {
        let (x, y) = (
            usize::try_from(x).unwrap_or_default(),
            usize::try_from(y).unwrap_or_default(),
        );
        let y8 = luma.get(y * WIDTH + x).copied().unwrap_or_default();
        Rgb(convert(y8, upsample(&blue, x, y), upsample(&red, x, y)))
    });
    Ok(match input.get(ORIENTATION).map(|flags| flags & 3) {
        Some(1) => rotate270(&image),
        Some(2) => rotate180(&image),
        Some(3) => rotate90(&image),
        _ => image,
    }
    .into())
}

fn upsample(plane: &[u8], x: usize, y: usize) -> i32 {
    let (column, row) = (x / 2, y / 2);
    let next_column = if x % 2 == 1 && column + 1 < CHROMA_WIDTH {
        column + 1
    } else {
        column
    };
    let next_row = if y % 2 == 1 && row + 1 < CHROMA_HEIGHT {
        row + 1
    } else {
        row
    };
    let sample = |row: usize, column: usize| {
        i32::from(
            plane
                .get(row * CHROMA_WIDTH + column)
                .copied()
                .unwrap_or_default(),
        )
    };
    (sample(row, column)
        + sample(row, next_column)
        + sample(next_row, column)
        + sample(next_row, next_column)
        + 2)
        >> 2
}

fn convert(luma: u8, c1: i32, c2: i32) -> [u8; 3] {
    let level = LUMA * i32::from(luma);
    let (c1, c2) = (c1 - C1_ZERO, c2 - C2_ZERO);
    let channel = |value: i32| {
        u8::try_from(((value + FIXED_HALF) >> FIXED_SHIFT).clamp(0, 255)).unwrap_or_default()
    };
    [
        channel(level + RED_FROM_C2 * c2),
        channel(level - GREEN_FROM_C1 * c1 - GREEN_FROM_C2 * c2),
        channel(level + BLUE_FROM_C1 * c1),
    ]
}
