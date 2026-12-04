use std::io::Read;

use bzip2::read::BzDecoder;
use crunch_core::BoxError;
use quick_xml::events::BytesStart;

use super::binary::{be32, slice, tail};
use super::codec::zlib;
use crate::config::MAX_EBOOK_BYTES;
use crate::container::{Dialect, attributes, extract};
use crate::markdown::Kind;

const MAGIC: &[u8] = b"SNBP000B";
const HEADER_SIZE: usize = 44;
const FILE_ENTRY: usize = 12;
const TAIL_SIZE: usize = 16;
const BLOCK_SIZE: usize = 0x8000;
const PLAIN_FILE: usize = 0x4100_0000;
const TOC_FILE: &str = "snbf/toc.snbf";
const CHAPTER_FOLDER: &str = "snbc/";

const DIALECT: Dialect = Dialect {
    paragraphs: &[b"text", b"title"],
    text: None,
    marks: &[],
    classify,
};

struct Header {
    files: usize,
    table_size: usize,
    binary_size: usize,
    plain_size: usize,
}

fn classify(element: &BytesStart<'_>) -> Option<Kind> {
    (element.local_name().as_ref() == b"title").then_some(Kind::Heading(2))
}

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    if !input.starts_with(MAGIC) {
        return Err("the file has no SNB header".into());
    }
    let header = Header {
        files: be32(input, 20)?.min(input.len() / FILE_ENTRY),
        table_size: be32(input, 28)?,
        binary_size: be32(input, 32)?,
        plain_size: be32(input, 36)?,
    };
    let table = zlib::inflate(slice(input, HEADER_SIZE, header.table_size)?)?;
    let plain = plain_stream(input, &header)?;
    let files = plain_files(&table, header.files, &plain)?;
    let file = |name: &str| {
        files
            .iter()
            .find_map(|(file, data)| (file == name).then_some(*data))
            .ok_or_else(|| BoxError::from(format!("the SNB book has no {name}")))
    };
    attributes(
        &String::from_utf8_lossy(file(TOC_FILE)?),
        b"chapter",
        b"src",
    )?
    .iter()
    .try_fold(String::new(), |mut markdown, source| {
        let path = format!("{CHAPTER_FOLDER}{source}");
        extract(
            &String::from_utf8_lossy(file(&path)?),
            &DIALECT,
            &mut markdown,
        )?;
        Ok(markdown)
    })
}

fn plain_stream(input: &[u8], header: &Header) -> Result<Vec<u8>, BoxError> {
    let tail_start = input
        .len()
        .checked_sub(TAIL_SIZE)
        .ok_or("the SNB book is truncated")?;
    let (size, offset) = (be32(input, tail_start)?, be32(input, tail_start + 4)?);
    let blocks = zlib::inflate(slice(input, offset, size)?)?;
    let first = header.binary_size.div_ceil(BLOCK_SIZE);
    let count = header.plain_size.div_ceil(BLOCK_SIZE);
    if header.plain_size > MAX_EBOOK_BYTES {
        return Err("the SNB book is too large".into());
    }
    (first..first + count).try_fold(Vec::new(), |mut plain, index| {
        let start = be32(&blocks, index * 4)?;
        let end = if index + 1 < first + count {
            be32(&blocks, (index + 1) * 4)?
        } else {
            offset
        };
        let data = input
            .get(start..end)
            .ok_or("the SNB block is out of bounds")?;
        if data.len() < BLOCK_SIZE {
            BzDecoder::new(data)
                .take(u64::try_from(BLOCK_SIZE)?)
                .read_to_end(&mut plain)?;
        } else {
            plain.extend_from_slice(data);
        }
        Ok(plain)
    })
}

fn plain_files<'a>(
    table: &'a [u8],
    count: usize,
    plain: &'a [u8],
) -> Result<Vec<(String, &'a [u8])>, BoxError> {
    let mut names = tail(table, count * FILE_ENTRY)?.split(|&byte| byte == 0);
    let mut position = 0;
    (0..count).try_fold(Vec::new(), |mut files, index| {
        let attributes = be32(table, index * FILE_ENTRY)?;
        let size = be32(table, index * FILE_ENTRY + 8)?;
        let name = String::from_utf8_lossy(names.next().unwrap_or_default()).into_owned();
        if attributes & PLAIN_FILE == PLAIN_FILE {
            files.push((name, slice(plain, position, size)?));
            position += size;
        }
        Ok(files)
    })
}
