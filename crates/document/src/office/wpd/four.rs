use super::charset::{ascii, code_page_437};
use super::text::Text;
use crate::markdown::Kind;

const TAB: u8 = 0x09;
const HARD_RETURN: u8 = 0x0a;
const HARD_PAGE: u8 = 0x0c;
const SOFT_RETURN: u8 = 0x0d;
const EXTENDED_CHARACTER: u8 = 0xe1;
const FIRST_GROUP: u8 = 0xc0;
const VARIABLE: u8 = 0;
const GROUP_SIZES: [u8; 63] = [
    6, 4, 3, 5, 5, 6, 4, 6, 8, 42, 3, 6, 4, 3, 4, 3, 6, 0, 0, 4, 4, 4, 6, 0, 4, 4, 4, 4, 0, 24, 4,
    0, 4, 3, 0, 150, 6, 23, 11, 3, 3, 0, 0, 0, 4, 0, 44, 18, 6, 106, 0, 100, 4, 0, 5, 0, 0, 0, 0,
    0, 0, 0, 0,
];

pub fn read(body: &[u8]) -> String {
    let mut text = Text::default();
    let mut position = 0;
    while let Some(&byte) = body.get(position) {
        position = match byte {
            TAB => push(&mut text, '\t', position),
            HARD_RETURN | HARD_PAGE => {
                text.end_paragraph(Kind::Paragraph);
                position + 1
            }
            SOFT_RETURN => {
                text.space();
                position + 1
            }
            0x20..=0x7f => push(&mut text, ascii(byte), position),
            FIRST_GROUP..=0xfe => group(body, position, byte, &mut text),
            _ => position + 1,
        };
    }
    text.finish(Kind::Paragraph)
}

fn push(text: &mut Text, character: char, position: usize) -> usize {
    text.push(character);
    position + 1
}

fn group(body: &[u8], position: usize, code: u8, text: &mut Text) -> usize {
    let size = GROUP_SIZES
        .get(usize::from(code - FIRST_GROUP))
        .copied()
        .unwrap_or(VARIABLE);
    let fixed_end = position + usize::from(size).saturating_sub(1);
    if size != VARIABLE && body.get(fixed_end) == Some(&code) {
        if code == EXTENDED_CHARACTER
            && let Some(&character) = body.get(position + 1)
        {
            text.push(code_page_437(character));
        }
        return fixed_end + 1;
    }
    body.get(position + 1..)
        .and_then(|rest| rest.iter().position(|&byte| byte == code))
        .map_or(body.len(), |offset| position + offset + 2)
}
