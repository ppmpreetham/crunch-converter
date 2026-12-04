use crunch_core::BoxError;
use image::imageops::{rotate90, rotate180, rotate270};
use image::{DynamicImage, GrayImage, ImageFormat, RgbImage, load_from_memory_with_format};

use super::bzz::decompress;
use super::iff::{Chunk, Kind, chunks};
use super::iw44::{self, Picture};
use super::jb2::{self, Page};
use crate::config::{MAX_PIXELS, MAX_REDUCTION};

const OLD_COPY_VERSION: u16 = 18;
const FRACTION_BITS: u32 = 4;
const FRACTION: i32 = 1 << FRACTION_BITS;
const PALETTE_VERSION: u8 = 0;
const PALETTE_DATA_FLAG: u8 = 0x80;
const WHITE: u8 = 255;

#[derive(Clone, Copy)]
enum Rotation {
    None,
    CounterClockwise,
    Half,
    Clockwise,
}

struct Info {
    width: usize,
    height: usize,
    version: u16,
    rotation: Rotation,
}

impl Info {
    fn parse(data: &[u8]) -> Result<Self, BoxError> {
        let byte = |index: usize| data.get(index).copied();
        let (Some(w0), Some(w1), Some(h0), Some(h1), Some(minor)) =
            (byte(0), byte(1), byte(2), byte(3), byte(4))
        else {
            return Err("the djvu page information is truncated".into());
        };
        let version = match byte(5) {
            Some(major) if major != 0xff => u16::from_le_bytes([minor, major]),
            _ => u16::from(minor),
        };
        let rotation = match byte(9).map(|flags| flags & 7) {
            Some(6) => Rotation::CounterClockwise,
            Some(2) => Rotation::Half,
            Some(5) => Rotation::Clockwise,
            _ => Rotation::None,
        };
        let width = usize::from(u16::from_be_bytes([w0, w1]));
        let height = usize::from(u16::from_be_bytes([h0, h1]));
        if width == 0 || height == 0 || width * height > MAX_PIXELS {
            return Err("the djvu page size is out of range".into());
        }
        Ok(Self {
            width,
            height,
            version,
            rotation,
        })
    }
}

#[derive(Default)]
struct Layers<'a> {
    info: Option<&'a [u8]>,
    dictionary: Option<&'a [u8]>,
    mask: Option<&'a [u8]>,
    background: Vec<&'a [u8]>,
    foreground: Option<&'a [u8]>,
    palette: Option<&'a [u8]>,
    background_jpeg: Option<&'a [u8]>,
    foreground_jpeg: Option<&'a [u8]>,
}

impl<'a> Layers<'a> {
    fn collect(chunks: &[Chunk<'a>]) -> Self {
        let mut layers = Self::default();
        for chunk in chunks {
            match chunk.kind {
                Kind::Info => layers.info = layers.info.or(Some(chunk.data)),
                Kind::Dictionary => layers.dictionary = layers.dictionary.or(Some(chunk.data)),
                Kind::Mask => layers.mask = layers.mask.or(Some(chunk.data)),
                Kind::Background => layers.background.push(chunk.data),
                Kind::Foreground => layers.foreground = layers.foreground.or(Some(chunk.data)),
                Kind::Palette => layers.palette = layers.palette.or(Some(chunk.data)),
                Kind::BackgroundJpeg => {
                    layers.background_jpeg = layers.background_jpeg.or(Some(chunk.data));
                }
                Kind::ForegroundJpeg => {
                    layers.foreground_jpeg = layers.foreground_jpeg.or(Some(chunk.data));
                }
                _ => {}
            }
        }
        layers
    }
}

pub fn render(body: &[u8], shared: Option<&[u8]>) -> Result<DynamicImage, BoxError> {
    let chunks = chunks(body)?;
    let layers = Layers::collect(&chunks);
    let info = Info::parse(
        layers
            .info
            .ok_or("the djvu page has no information chunk")?,
    )?;
    let dictionary = layers
        .dictionary
        .or(shared)
        .map(jb2::dictionary)
        .transpose()?;
    let mask = layers
        .mask
        .map(|data| jb2::page(data, dictionary.as_ref(), info.version <= OLD_COPY_VERSION))
        .transpose()?
        .filter(|mask| mask.width == info.width && mask.height == info.height);
    let background = picture(&layers.background, layers.background_jpeg)?;
    let foreground = picture(
        &layers.foreground.into_iter().collect::<Vec<_>>(),
        layers.foreground_jpeg,
    )?;
    let image = match (&mask, background, foreground) {
        (Some(mask), None, None) if layers.palette.is_none() => bilevel(mask),
        (mask, background, foreground) => {
            let mut canvas = match background {
                Some(background) => enlarge(background, info.width, info.height)?,
                None => vec![WHITE; info.width * info.height * 3],
            };
            if let Some(mask) = mask {
                stencil(
                    &mut canvas,
                    info.width,
                    mask,
                    foreground.as_ref(),
                    layers.palette,
                )?;
            }
            upright(info.width, info.height, &canvas)?
        }
    };
    Ok(rotate(image, info.rotation))
}

fn picture(wavelets: &[&[u8]], jpeg: Option<&[u8]>) -> Result<Option<Picture>, BoxError> {
    if !wavelets.is_empty() {
        return iw44::decode(wavelets).map(Some);
    }
    let Some(jpeg) = jpeg else {
        return Ok(None);
    };
    let rgb = load_from_memory_with_format(jpeg, ImageFormat::Jpeg)?.to_rgb8();
    let (width, height) = (
        usize::try_from(rgb.width())?,
        usize::try_from(rgb.height())?,
    );
    let rows: Vec<&[u8]> = rgb.as_raw().chunks_exact(width * 3).rev().collect();
    Ok(Some(Picture {
        width,
        height,
        rgb: rows.concat(),
    }))
}

fn reduction(width: usize, height: usize, picture: &Picture) -> Result<usize, BoxError> {
    (1..=MAX_REDUCTION)
        .find(|red| {
            width.div_ceil(*red) == picture.width && height.div_ceil(*red) == picture.height
        })
        .ok_or_else(|| "the djvu layer size does not match the page".into())
}

fn coordinates(input: usize, output: usize, red: usize) -> Result<Vec<i32>, BoxError> {
    let out = i32::try_from(red)?;
    let limit = (i32::try_from(input)? - 1) * FRACTION;
    let mut y = (FRACTION + out) / (2 * out) - FRACTION / 2;
    let mut z = out / 2;
    Ok((0..output)
        .map(|_| {
            let coordinate = y.min(limit);
            z += FRACTION;
            y += z / out;
            z %= out;
            coordinate
        })
        .collect())
}

fn blend(lower: u8, upper: u8, fraction: i32) -> u8 {
    let (lower, upper) = (i32::from(lower), i32::from(upper));
    u8::try_from(lower + (((upper - lower) * fraction + FRACTION / 2) >> FRACTION_BITS))
        .unwrap_or_default()
}

fn enlarge(picture: Picture, width: usize, height: usize) -> Result<Vec<u8>, BoxError> {
    let red = reduction(width, height, &picture)?;
    if red == 1 {
        return Ok(picture.rgb);
    }
    let rows = coordinates(picture.height, height, red)?;
    let columns = coordinates(picture.width, width, red)?;
    let last_row = i32::try_from(picture.height)? - 1;
    let last_column = i32::try_from(picture.width)? - 1;
    let stride = picture.width * 3;
    let row = |index: i32| {
        let index = usize::try_from(index.clamp(0, last_row)).unwrap_or_default();
        picture
            .rgb
            .get(index * stride..(index + 1) * stride)
            .unwrap_or_default()
    };
    let mut canvas = Vec::with_capacity(width * height * 3);
    let mut line = vec![0u8; stride];
    for fy in rows {
        let (lower, upper) = (row(fy >> FRACTION_BITS), row((fy >> FRACTION_BITS) + 1));
        for ((slot, low), high) in line.iter_mut().zip(lower).zip(upper) {
            *slot = blend(*low, *high, fy & (FRACTION - 1));
        }
        for fx in &columns {
            let pixel =
                |index: i32| usize::try_from(index.clamp(0, last_column)).unwrap_or_default() * 3;
            let (left, right) = (pixel(fx >> FRACTION_BITS), pixel((fx >> FRACTION_BITS) + 1));
            for channel in 0..3 {
                let (low, high) = (line.get(left + channel), line.get(right + channel));
                let (Some(low), Some(high)) = (low, high) else {
                    return Err("the djvu layer is truncated".into());
                };
                canvas.push(blend(*low, *high, fx & (FRACTION - 1)));
            }
        }
    }
    Ok(canvas)
}

fn rasterize(mask: &Page) -> Vec<bool> {
    let mut bits = vec![false; mask.width * mask.height];
    for (left, bottom, shape) in mask.blits() {
        paint(
            mask.width,
            mask.height,
            left,
            bottom,
            shape.ink(),
            |index| {
                if let Some(bit) = bits.get_mut(index) {
                    *bit = true;
                }
            },
        );
    }
    bits
}

fn paint(
    width: usize,
    height: usize,
    left: isize,
    bottom: isize,
    ink: impl Iterator<Item = (usize, usize)>,
    mut set: impl FnMut(usize),
) {
    for (x, y) in ink {
        let (Ok(x), Ok(y)) = (isize::try_from(x), isize::try_from(y)) else {
            continue;
        };
        let (Ok(column), Ok(row)) = (usize::try_from(left + x), usize::try_from(bottom + y)) else {
            continue;
        };
        if column < width && row < height {
            set(row * width + column);
        }
    }
}

fn stencil(
    canvas: &mut [u8],
    width: usize,
    mask: &Page,
    foreground: Option<&Picture>,
    palette: Option<&[u8]>,
) -> Result<(), BoxError> {
    if let Some(colors) = palette
        .map(|data| Palette::parse(data, mask.blit_count()))
        .transpose()?
        .flatten()
    {
        for ((left, bottom, shape), color) in mask.blits().zip(colors.of_blits()) {
            paint(
                mask.width,
                mask.height,
                left,
                bottom,
                shape.ink(),
                |index| {
                    if let Some(pixel) = canvas.get_mut(index * 3..index * 3 + 3) {
                        pixel.copy_from_slice(&color);
                    }
                },
            );
        }
        return Ok(());
    }
    let red = foreground
        .map(|picture| reduction(width, mask.height, picture))
        .transpose()?;
    for (index, _) in rasterize(mask).iter().enumerate().filter(|(_, bit)| **bit) {
        let color = match (foreground, red) {
            (Some(picture), Some(red)) => {
                let (x, y) = ((index % width) / red, (index / width) / red);
                let start = (y * picture.width + x) * 3;
                picture
                    .rgb
                    .get(start..start + 3)
                    .ok_or("the djvu foreground is truncated")?
            }
            _ => &[0, 0, 0],
        };
        if let Some(pixel) = canvas.get_mut(index * 3..index * 3 + 3) {
            pixel.copy_from_slice(color);
        }
    }
    Ok(())
}

struct Palette {
    colors: Vec<[u8; 3]>,
    indices: Vec<usize>,
}

impl Palette {
    fn parse(data: &[u8], blits: usize) -> Result<Option<Self>, BoxError> {
        let (&[version, high, low], rest) = data
            .split_first_chunk::<3>()
            .ok_or("the djvu palette is truncated")?;
        if version & 0x7f != PALETTE_VERSION {
            return Err("the djvu palette version is unsupported".into());
        }
        let size = usize::from(u16::from_be_bytes([high, low]));
        let table = rest
            .get(..size * 3)
            .ok_or("the djvu palette is truncated")?;
        let colors: Vec<[u8; 3]> = table
            .as_chunks::<3>()
            .0
            .iter()
            .map(|bgr| [bgr[2], bgr[1], bgr[0]])
            .collect();
        if version & PALETTE_DATA_FLAG == 0 {
            return Ok(None);
        }
        let rest = rest.get(size * 3..).unwrap_or_default();
        let (&count, packed) = rest
            .split_first_chunk::<3>()
            .ok_or("the djvu palette is truncated")?;
        let count = usize::try_from(u32::from_be_bytes([0, count[0], count[1], count[2]]))?;
        let indices = decompress(packed)?
            .as_chunks::<2>()
            .0
            .iter()
            .take(count)
            .map(|pair| usize::from(u16::from_be_bytes([pair[0], pair[1]])))
            .collect::<Vec<_>>();
        if indices.len() != count
            || count != blits
            || indices.iter().any(|index| *index >= colors.len())
        {
            return Ok(None);
        }
        Ok(Some(Self { colors, indices }))
    }

    fn of_blits(&self) -> impl Iterator<Item = [u8; 3]> + '_ {
        self.indices
            .iter()
            .filter_map(|index| self.colors.get(*index).copied())
    }
}

fn bilevel(mask: &Page) -> DynamicImage {
    let bits = rasterize(mask);
    let rows: Vec<u8> = bits
        .chunks_exact(mask.width)
        .rev()
        .flatten()
        .map(|bit| if *bit { 0 } else { WHITE })
        .collect();
    let (Ok(width), Ok(height)) = (u32::try_from(mask.width), u32::try_from(mask.height)) else {
        return DynamicImage::new_luma8(1, 1);
    };
    GrayImage::from_raw(width, height, rows)
        .map_or_else(|| DynamicImage::new_luma8(1, 1), DynamicImage::ImageLuma8)
}

fn upright(width: usize, height: usize, canvas: &[u8]) -> Result<DynamicImage, BoxError> {
    let rows: Vec<u8> = canvas
        .chunks_exact(width * 3)
        .rev()
        .flatten()
        .copied()
        .collect();
    let image = RgbImage::from_raw(u32::try_from(width)?, u32::try_from(height)?, rows)
        .ok_or("the djvu canvas does not match the page size")?;
    Ok(DynamicImage::ImageRgb8(image))
}

fn rotate(image: DynamicImage, rotation: Rotation) -> DynamicImage {
    match (rotation, image) {
        (Rotation::None, image) => image,
        (Rotation::Half, DynamicImage::ImageLuma8(gray)) => rotate180(&gray).into(),
        (Rotation::CounterClockwise, DynamicImage::ImageLuma8(gray)) => rotate270(&gray).into(),
        (Rotation::Clockwise, DynamicImage::ImageLuma8(gray)) => rotate90(&gray).into(),
        (Rotation::Half, image) => rotate180(&image.to_rgb8()).into(),
        (Rotation::CounterClockwise, image) => rotate270(&image.to_rgb8()).into(),
        (Rotation::Clockwise, image) => rotate90(&image.to_rgb8()).into(),
    }
}
