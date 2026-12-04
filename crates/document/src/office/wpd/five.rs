use super::charset::{ascii, extended};
use super::text::Text;
use super::u16_le;
use crate::markdown::Kind;

const HARD_RETURN: u8 = 0x0a;
const SOFT_PAGE: u8 = 0x0b;
const HARD_PAGE: u8 = 0x0c;
const SOFT_RETURN: u8 = 0x0d;
const EXTENDED_CHARACTER: u8 = 0xc0;
const TAB: u8 = 0xc1;
const INDENT: u8 = 0xc2;
const BACK_TAB: u8 = 0x10;
const FIRST_FIXED: u8 = 0xc0;
const FIXED_SIZES: [usize; 16] = [4, 9, 11, 3, 3, 5, 6, 7, 4, 5, 6, 6, 8, 10, 10, 12];

pub fn read(body: &[u8]) -> String {
    let mut text = Text::default();
    let mut position = 0;
    while let Some(&byte) = body.get(position) {
        position += match byte {
            HARD_RETURN | HARD_PAGE | 0x8c | 0x90 | 0x99 => {
                text.end_paragraph(Kind::Paragraph);
                1
            }
            SOFT_PAGE | SOFT_RETURN | 0x93..=0x95 => {
                text.space();
                1
            }
            0x20..=0x7e => single(&mut text, ascii(byte)),
            0xa0 => single(&mut text, '\u{a0}'),
            0xa9..=0xab => single(&mut text, '-'),
            FIRST_FIXED..=0xcf => fixed(body, position, byte, &mut text),
            0xd0..=0xfe => variable(body, position, byte),
            _ => 1,
        };
    }
    text.finish(Kind::Paragraph)
}

fn single(text: &mut Text, character: char) -> usize {
    text.push(character);
    1
}

fn fixed(body: &[u8], position: usize, code: u8, text: &mut Text) -> usize {
    let size = FIXED_SIZES
        .get(usize::from(code - FIRST_FIXED))
        .copied()
        .unwrap_or(1);
    if body.get(position + size - 1) != Some(&code) {
        return 1;
    }
    let first = body.get(position + 1).copied().unwrap_or_default();
    match code {
        EXTENDED_CHARACTER => {
            let charset = body.get(position + 2).copied().unwrap_or_default();
            text.push(extended(charset, first));
        }
        TAB if first != BACK_TAB => text.push('\t'),
        INDENT => text.push('\t'),
        _ => {}
    }
    size
}

fn variable(body: &[u8], position: usize, code: u8) -> usize {
    let Some(length) = u16_le(body, position + 2).map(usize::from) else {
        return 1;
    };
    let consistent = u16_le(body, position + length)
        == Some(u16::try_from(length).unwrap_or_default())
        && body.get(position + length + 2) == body.get(position + 1)
        && body.get(position + length + 3) == Some(&code);
    if consistent { length + 4 } else { 1 }
}
