use std::io::{Cursor, Read};

use cfb::CompoundFile;
use crunch_core::BoxError;

pub fn stream(input: &[u8], path: &str) -> Result<Vec<u8>, BoxError> {
    let mut data = Vec::new();
    CompoundFile::open(Cursor::new(input))?
        .open_stream(path)?
        .read_to_end(&mut data)?;
    Ok(data)
}

pub fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, BoxError> {
    Ok(u16::from_le_bytes(
        bytes
            .get(offset..offset + 2)
            .ok_or("the record is truncated")?
            .try_into()?,
    ))
}

pub fn u32_at(bytes: &[u8], offset: usize) -> Result<usize, BoxError> {
    Ok(usize::try_from(u32::from_le_bytes(
        bytes
            .get(offset..offset + 4)
            .ok_or("the record is truncated")?
            .try_into()?,
    ))?)
}

pub fn utf16(bytes: &[u8]) -> String {
    char::decode_utf16(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair)),
    )
    .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
    .collect()
}
