use crunch_core::BoxError;

use super::compound::{stream, u16_at, u32_at, utf16};
use crate::markup::{self, Markup};

const FLAGS: usize = 0x0a;
const TABLE_ONE: u16 = 0x0200;
const CLX_OFFSET: usize = 0x01a2;
const CLX_LENGTH: usize = 0x01a6;
const PROPERTY_RECORD: u8 = 1;
const PIECE_TABLE: u8 = 2;
const COMPRESSED: usize = 0x4000_0000;

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let word = stream(input, "WordDocument")?;
    let table_name = if u16_at(&word, FLAGS)? & TABLE_ONE == 0 {
        "0Table"
    } else {
        "1Table"
    };
    let table = stream(input, table_name)?;
    let start = u32_at(&word, CLX_OFFSET)?;
    let clx = table
        .get(start..start + u32_at(&word, CLX_LENGTH)?)
        .ok_or("the piece table is outside the table stream")?;
    let pieces = piece_table(clx)?;
    let count = pieces.len().saturating_sub(4) / 12;
    let text = (0..count)
        .map(|index| piece(&word, pieces, count, index))
        .collect::<Result<String, BoxError>>()?;
    markup::read(&clean(&text), Markup::Text)
}

fn piece_table(mut clx: &[u8]) -> Result<&[u8], BoxError> {
    while let Some(&kind) = clx.first() {
        match kind {
            PROPERTY_RECORD => {
                clx = clx
                    .get(3 + usize::from(u16_at(clx, 1)?)..)
                    .ok_or("a property record is truncated")?;
            }
            PIECE_TABLE => {
                return clx
                    .get(5..5 + u32_at(clx, 1)?)
                    .ok_or_else(|| "the piece table is truncated".into());
            }
            _ => return Err("the piece table is malformed".into()),
        }
    }
    Err("the document has no piece table".into())
}

fn piece(word: &[u8], pieces: &[u8], count: usize, index: usize) -> Result<String, BoxError> {
    let characters = u32_at(pieces, 4 * (index + 1))? - u32_at(pieces, 4 * index)?;
    let position = u32_at(pieces, 4 * (count + 1) + 8 * index + 2)?;
    let (start, length) = if position & COMPRESSED == 0 {
        (position, characters * 2)
    } else {
        ((position & !COMPRESSED) / 2, characters)
    };
    let bytes = word
        .get(start..start + length)
        .ok_or("a text piece is outside the document stream")?;
    Ok(if position & COMPRESSED == 0 {
        utf16(bytes)
    } else {
        bytes.iter().copied().map(char::from).collect()
    })
}

fn clean(text: &str) -> String {
    text.chars()
        .fold((String::new(), false), |(mut clean, hidden), character| {
            match character {
                '\u{13}' => return (clean, true),
                '\u{14}' | '\u{15}' => return (clean, false),
                _ if hidden => return (clean, true),
                '\r' | '\u{c}' => clean.push_str("\n\n"),
                '\u{b}' => clean.push('\n'),
                '\u{7}' => clean.push('\t'),
                other if other.is_control() && other != '\t' => {}
                other => clean.push(other),
            }
            (clean, false)
        })
        .0
}
