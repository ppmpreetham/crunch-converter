use std::io::Read;

use crunch_core::BoxError;
use flate2::read::DeflateDecoder;

use super::compound::{stream, u16_at, u32_at};
use crate::config::MAX_PARTS;
use crate::container::Package;
use crate::container::{Dialect, extract};
use crate::markdown::{Kind, push_block};

const DIALECT: Dialect = Dialect {
    paragraphs: &[b"p"],
    text: Some(b"t"),
    marks: &[(b"lineBreak", "\n"), (b"tab", "\t")],
    classify: |_| None,
};

const COMPRESSED_FLAG_OFFSET: usize = 36;
const PARAGRAPH_TEXT: usize = 67;
const LONG_RECORD: usize = 0xfff;
const CONTROL_WIDTH: usize = 8;

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let mut markdown = String::new();
    Package::open(input)?
        .numbered(0, |index| format!("Contents/section{index}.xml"))
        .try_for_each(|(_, xml)| extract(&xml, &DIALECT, &mut markdown))?;
    Ok(markdown)
}

pub fn read_binary(input: &[u8]) -> Result<String, BoxError> {
    let compressed = stream(input, "FileHeader")?
        .get(COMPRESSED_FLAG_OFFSET)
        .is_some_and(|flags| flags & 1 == 1);
    (0..MAX_PARTS)
        .map_while(|index| stream(input, &format!("BodyText/Section{index}")).ok())
        .try_fold(String::new(), |mut markdown, section| {
            let records = if compressed {
                let mut records = Vec::new();
                DeflateDecoder::new(section.as_slice()).read_to_end(&mut records)?;
                records
            } else {
                section
            };
            push_records(&mut markdown, &records)?;
            Ok(markdown)
        })
}

fn push_records(markdown: &mut String, records: &[u8]) -> Result<(), BoxError> {
    let mut position = 0;
    while position + 4 <= records.len() {
        let header = u32_at(records, position)?;
        let (start, size) = match header >> 20 {
            LONG_RECORD => (position + 8, u32_at(records, position + 4)?),
            size => (position + 4, size),
        };
        if header & 0x3ff == PARAGRAPH_TEXT {
            let text = records
                .get(start..start + size)
                .ok_or("a paragraph is truncated")?;
            push_block(markdown, Kind::Paragraph, &paragraph(text)?);
        }
        position = start + size;
    }
    Ok(())
}

fn paragraph(bytes: &[u8]) -> Result<String, BoxError> {
    let mut text = String::new();
    let mut index = 0;
    while index + 2 <= bytes.len() {
        let unit = u16_at(bytes, index)?;
        index += 2;
        match unit {
            0 | 13 | 24..=31 => {}
            10 => text.push('\n'),
            1..=9 | 11 | 12 | 14..=23 => {
                if unit == 9 {
                    text.push('\t');
                }
                index += (CONTROL_WIDTH - 1) * 2;
            }
            _ => text.extend(
                char::decode_utf16([unit]).map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER)),
            ),
        }
    }
    Ok(text)
}
