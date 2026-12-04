use crunch_core::BoxError;

use super::binary::{le32, slice};
use super::codec::{windows1252, zlib};
use crate::markup::{self, Markup};

const MAGIC: &[u8] = b"\xb0\x0c\xb0\x0c\x02\x00NUVO\x00\x00\x00\x00";
const TOC_OFFSET: usize = 24;
const ENTRY_SIZE: usize = 44;
const NAME_SIZE: usize = 32;
const COMPRESSED: usize = 8;
const ENCRYPTED: [usize; 2] = [1, 2];
const HTML_SUFFIX: &[u8] = b"html";

struct Entry<'a> {
    name: &'a [u8],
    size: usize,
    offset: usize,
    flags: usize,
}

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    if !input.starts_with(MAGIC) {
        return Err("the file has no RocketBook header".into());
    }
    let toc = le32(input, TOC_OFFSET)?;
    let count = le32(input, toc)?.min(input.len() / ENTRY_SIZE);
    (0..count)
        .map(|index| entry(input, toc + 4 + index * ENTRY_SIZE))
        .filter(|entry| {
            entry.as_ref().map_or(true, |entry| {
                entry.name.to_ascii_lowercase().ends_with(HTML_SUFFIX)
                    && !ENCRYPTED.contains(&entry.flags)
            })
        })
        .try_fold(String::new(), |mut markdown, entry| {
            let html = windows1252::decode(&page(input, &entry?)?);
            markdown.push_str(&markup::read(&html, Markup::Html)?);
            markdown.push_str("\n\n");
            Ok(markdown)
        })
}

fn entry(input: &[u8], offset: usize) -> Result<Entry<'_>, BoxError> {
    let name = slice(input, offset, NAME_SIZE)?;
    Ok(Entry {
        name: name.split(|&byte| byte == 0).next().unwrap_or(name),
        size: le32(input, offset + NAME_SIZE)?,
        offset: le32(input, offset + NAME_SIZE + 4)?,
        flags: le32(input, offset + NAME_SIZE + 8)?,
    })
}

fn page(input: &[u8], entry: &Entry<'_>) -> Result<Vec<u8>, BoxError> {
    if entry.flags != COMPRESSED {
        return Ok(slice(input, entry.offset, entry.size)?.to_vec());
    }
    let chunks = le32(input, entry.offset)?.min(input.len() / 4);
    let mut start = entry.offset + 8 + chunks * 4;
    (0..chunks).try_fold(Vec::new(), |mut text, index| {
        let size = le32(input, entry.offset + 8 + index * 4)?;
        text.extend(zlib::inflate(slice(input, start, size)?)?);
        start += size;
        Ok(text)
    })
}
