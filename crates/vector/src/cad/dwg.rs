use crunch_core::{BoxError, Format};

use crate::bytes::{slice, u32_le, usize_le};
use crate::drawing::dib_thumbnail;
use crate::metafile::wmf;
use crate::svg::thumbnail;

const VERSION_PREFIX: &[u8] = b"AC10";
const IMAGE_SEEKER: usize = 0x0D;
const SENTINEL: [u8; 16] = [
    0x1F, 0x25, 0x6D, 0x07, 0xD4, 0x36, 0x28, 0x28, 0x9D, 0x57, 0xCA, 0x3F, 0x9D, 0x44, 0x10, 0x2B,
];
const ENTRY_SIZE: usize = 9;
const CODE_HEADER: u8 = 1;
const CODE_BMP: u8 = 2;
const CODE_WMF: u8 = 3;
const CODE_PNG: u8 = 6;
const PNG_SIGNATURE: &[u8] = b"\x89PNG";
const BITMAP_INFO_HEADER: u32 = 40;
const PLACEABLE_KEY: u32 = 0x9AC6_CDD7;

#[derive(Clone, Copy)]
struct Entry {
    code: u8,
    start: usize,
    size: usize,
}

fn locate(input: &[u8]) -> Option<usize> {
    let seeker = usize_le(input, IMAGE_SEEKER).ok();
    seeker
        .filter(|seeker| input.get(*seeker..seeker + SENTINEL.len()) == Some(SENTINEL.as_slice()))
        .or_else(|| {
            input
                .windows(SENTINEL.len())
                .position(|window| window == SENTINEL)
        })
}

fn plausible(code: u8, data: &[u8]) -> bool {
    match code {
        CODE_PNG => data.starts_with(PNG_SIGNATURE),
        CODE_BMP => u32_le(data, 0).is_ok_and(|size| size == BITMAP_INFO_HEADER),
        CODE_WMF => u32_le(data, 0)
            .is_ok_and(|key| key == PLACEABLE_KEY || key & 0xFFFF == 1 || key & 0xFFFF == 2),
        _ => false,
    }
}

fn entries(input: &[u8], start: usize) -> Result<Vec<Entry>, BoxError> {
    let directory = start + SENTINEL.len() + 4;
    let count = usize::from(
        *input
            .get(directory)
            .ok_or("the DWG preview directory is cut short")?,
    );
    (0..count)
        .map(|index| {
            let at = directory + 1 + index * ENTRY_SIZE;
            Ok(Entry {
                code: *input
                    .get(at)
                    .ok_or("the DWG preview directory is cut short")?,
                start: usize_le(input, at + 1)?,
                size: usize_le(input, at + 5)?,
            })
        })
        .collect()
}

fn image<'a>(input: &'a [u8], start: usize, list: &[Entry], wanted: Entry) -> Option<&'a [u8]> {
    if let Ok(data) = slice(input, wanted.start, wanted.size)
        && plausible(wanted.code, data)
    {
        return Some(data);
    }
    let mut offset = start + SENTINEL.len() + 5 + list.len() * ENTRY_SIZE;
    for entry in list {
        if entry.code == wanted.code {
            return slice(input, offset, entry.size)
                .ok()
                .filter(|data| plausible(entry.code, data));
        }
        offset = offset.saturating_add(entry.size);
    }
    None
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    if !input.starts_with(VERSION_PREFIX) {
        return Err("this is not an AutoCAD R13 or later drawing".into());
    }
    let start =
        locate(input).ok_or("the drawing has no preview image (R2007 files store it encoded)")?;
    let list = entries(input, start)?;
    for code in [CODE_PNG, CODE_BMP, CODE_WMF] {
        let Some(wanted) = list
            .iter()
            .copied()
            .find(|entry| entry.code == code && entry.code != CODE_HEADER)
        else {
            continue;
        };
        let Some(data) = image(input, start, &list, wanted) else {
            continue;
        };
        return match code {
            CODE_PNG => thumbnail(data, Format::Png),
            CODE_BMP => dib_thumbnail(data),
            _ => wmf::to_svg(data),
        };
    }
    Err("the drawing preview has no PNG, BMP or WMF image".into())
}
