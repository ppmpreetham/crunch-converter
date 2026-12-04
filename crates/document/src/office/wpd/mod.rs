mod charset;
mod five;
mod four;
mod six;
mod text;

use crunch_core::BoxError;

use super::compound::{u16_at, u32_at};

const MAGIC: &[u8] = b"WPC";
const MAGIC_OFFSET: usize = 1;
const DOCUMENT_OFFSET: usize = 4;
const FILE_TYPE: usize = 9;
const MAJOR_VERSION: usize = 10;
const ENCRYPTION: usize = 12;
const DOCUMENT: u8 = 0x0a;
const VERSION_FIVE: u8 = 0;
const VERSION_SIX: u8 = 2;
const LOCKED_MAGIC: &[u8] = &[0xfe, 0xff, 0x61, 0x61];
const LOCKED_CHECKSUM: usize = 4;
const LOCKED_BODY: usize = 6;

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    if input.get(MAGIC_OFFSET..MAGIC_OFFSET + MAGIC.len()) != Some(MAGIC) {
        return read_four(input);
    }
    if u16_at(input, ENCRYPTION)? != 0 {
        return Err("the WordPerfect document is password protected".into());
    }
    let start = u32_at(input, DOCUMENT_OFFSET)?;
    let body = input
        .get(start..)
        .ok_or("the document area is outside the file")?;
    match (input.get(FILE_TYPE), input.get(MAJOR_VERSION)) {
        (Some(&DOCUMENT), Some(&VERSION_FIVE)) => Ok(five::read(body)),
        (Some(&DOCUMENT), Some(&VERSION_SIX)) => Ok(six::read(input, body)),
        _ => Err("this WordPerfect file type or version is not supported".into()),
    }
}

fn read_four(input: &[u8]) -> Result<String, BoxError> {
    if !input.starts_with(LOCKED_MAGIC) {
        return Ok(four::read(input));
    }
    if u16_at(input, LOCKED_CHECKSUM)? != 0 {
        return Err("the WordPerfect document is password protected".into());
    }
    Ok(four::read(input.get(LOCKED_BODY..).unwrap_or_default()))
}

fn u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}
