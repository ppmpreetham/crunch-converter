use crunch_core::{BoxError, Format};

use crate::bytes::{i32_le, slice, u16_le, u32_le, usize_le};
use crate::config::MAX_RECORDS;
use crate::metafile::{emf, wmf};
use crate::svg::{dib_to_bmp, thumbnail};

const PROPERTY_SET_OFFSET: usize = 0x2C;
const PIDSI_THUMBNAIL: u32 = 0x11;
const VT_CF: u16 = 0x47;
const CLIPBOARD_WINDOWS: i32 = -1;
const CF_METAFILEPICT: u32 = 3;
const CF_DIB: u32 = 8;
const CF_ENHMETAFILE: u32 = 14;
const METAFILEPICT_HEADER: usize = 8;

pub fn dib_thumbnail(dib: &[u8]) -> Result<Vec<u8>, BoxError> {
    thumbnail(&dib_to_bmp(dib)?, Format::Bmp)
}

pub fn summary_thumbnail(summary: &[u8]) -> Result<Vec<u8>, BoxError> {
    let section = usize_le(summary, PROPERTY_SET_OFFSET)?;
    let count = usize_le(summary, section + 4)?.min(MAX_RECORDS);
    let value = (0..count)
        .find_map(|index| {
            let entry = section + 8 + index * 8;
            (u32_le(summary, entry).ok()? == PIDSI_THUMBNAIL)
                .then(|| usize_le(summary, entry + 4).ok())
                .flatten()
        })
        .map(|offset| section + offset)
        .ok_or("the document has no thumbnail")?;
    if u16_le(summary, value)? != VT_CF || i32_le(summary, value + 8)? != CLIPBOARD_WINDOWS {
        return Err("the thumbnail is not a Windows clipboard picture".into());
    }
    let size = usize_le(summary, value + 4)?;
    let data = slice(summary, value + 16, size.saturating_sub(8))?;
    match u32_le(summary, value + 12)? {
        CF_METAFILEPICT => wmf::to_svg(data.get(METAFILEPICT_HEADER..).unwrap_or_default()),
        CF_DIB => dib_thumbnail(data),
        CF_ENHMETAFILE => emf::to_svg(data),
        _ => Err("the thumbnail uses an unknown clipboard format".into()),
    }
}
