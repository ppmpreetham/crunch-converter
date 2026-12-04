use crunch_core::BoxError;

use crate::config::MAX_EBOOK_BYTES;
use crate::ebook::binary::{be16, be32, byte};
use crate::ebook::codec::huffcdic::Huffman;
use crate::ebook::codec::palmdoc;
use crate::ebook::palm::Database;

const STORED: usize = 1;
const PALM_DOC: usize = 2;
const HUFF_CDIC: usize = 0x4448;
const RECORD_COUNT: usize = 8;
const HEADER_LENGTH: usize = 20;
const EXTRA_FLAGS: usize = 0xf2;
const MIN_EXTRA_HEADER: usize = 0xe4;
const MAX_HEADER: usize = 500;
const HUFF_OFFSET: usize = 0x70;
const HUFF_COUNT: usize = 0x74;
const TRAILING_BITS: usize = 28;

enum Packing {
    Stored,
    PalmDoc,
    Huffman(Box<Huffman>),
}

pub fn extract(database: &Database<'_>, base: usize) -> Result<Vec<u8>, BoxError> {
    let header = database.record(base)?;
    let mut packing = match be16(header, 0)? {
        STORED => Packing::Stored,
        PALM_DOC => Packing::PalmDoc,
        HUFF_CDIC => Packing::Huffman(Box::new(huffman(database, base, header)?)),
        other => return Err(format!("unknown Kindle compression {other}").into()),
    };
    let length = be32(header, HEADER_LENGTH)?;
    let flags = match length {
        MIN_EXTRA_HEADER..=MAX_HEADER => be16(header, EXTRA_FLAGS)?,
        _ => 0,
    };
    let mut text = Vec::new();
    (base + 1..=base + be16(header, RECORD_COUNT)?)
        .take_while(|&index| index < database.count())
        .try_for_each(|index| {
            let record = database.record(index)?;
            let body = record
                .get(..record.len().saturating_sub(trailing_size(record, flags)))
                .unwrap_or_default();
            match &mut packing {
                Packing::Stored => text.extend_from_slice(body),
                Packing::PalmDoc => text.extend(palmdoc::decompress(body)),
                Packing::Huffman(huffman) => text.extend(huffman.unpack(body)?),
            }
            if text.len() > MAX_EBOOK_BYTES {
                return Err(BoxError::from("the Kindle text is too large"));
            }
            Ok(())
        })?;
    if text.last() == Some(&b'#') {
        text.pop();
    }
    text.retain(|&value| value != 0);
    Ok(text)
}

fn huffman(database: &Database<'_>, base: usize, header: &[u8]) -> Result<Huffman, BoxError> {
    let first = base + be32(header, HUFF_OFFSET)?;
    let count = be32(header, HUFF_COUNT)?.min(database.count());
    let records = (first..first + count)
        .map(|index| database.record(index))
        .collect::<Result<Vec<_>, _>>()?;
    let (huff, dictionaries) = records
        .split_first()
        .ok_or("the Kindle book has no Huff record")?;
    Huffman::new(huff, dictionaries.iter().copied())
}

fn trailing_size(record: &[u8], flags: usize) -> usize {
    let mut size = (1..16)
        .filter(|bit| (flags >> bit) & 1 == 1)
        .fold(0, |size, _| {
            size + trailing_entry(record, record.len().saturating_sub(size))
        });
    if flags & 1 == 1
        && let Some(position) = record.len().checked_sub(size + 1)
    {
        size += byte(record, position).map_or(1, |value| usize::from(value & 3) + 1);
    }
    size
}

fn trailing_entry(record: &[u8], mut end: usize) -> usize {
    let (mut value, mut shift) = (0, 0);
    while let Some(position) = end.checked_sub(1)
        && let Some(&byte) = record.get(position)
    {
        value |= usize::from(byte & 0x7f) << shift;
        shift += 7;
        end = position;
        if byte & 0x80 != 0 || shift >= TRAILING_BITS || end == 0 {
            break;
        }
    }
    value
}
