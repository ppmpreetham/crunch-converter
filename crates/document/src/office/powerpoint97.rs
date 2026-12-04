use std::fmt::Write;

use crunch_core::BoxError;

use super::compound::{stream, u16_at, u32_at, utf16};
use crate::markdown::{Kind, push_block};

const HEADER: usize = 8;
const CONTAINER: u8 = 0x0f;
const MAIN_MASTER: u16 = 0x03f8;
const SLIDE: u16 = 0x03ee;
const TEXT_CHARS: u16 = 0x0fa0;
const TEXT_BYTES: u16 = 0x0fa8;

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let data = stream(input, "PowerPoint Document")?;
    let mut markdown = String::new();
    let (mut position, mut slide) = (0, 0);
    while let Some(header) = data.get(position..position + HEADER) {
        let (version, kind, length) = (header[0] & 0x0f, u16_at(header, 2)?, u32_at(header, 4)?);
        let body = position + HEADER;
        let content = data.get(body..body + length).unwrap_or_default();
        match kind {
            SLIDE => {
                slide += 1;
                write!(markdown, "## Slide {slide}\n\n")?;
            }
            TEXT_CHARS => push_paragraphs(&mut markdown, &utf16(content)),
            TEXT_BYTES => push_paragraphs(
                &mut markdown,
                &content.iter().copied().map(char::from).collect::<String>(),
            ),
            _ => {}
        }
        position = if version == CONTAINER && kind != MAIN_MASTER && tiles(content) {
            body
        } else {
            body + length
        };
    }
    Ok(markdown)
}

fn tiles(body: &[u8]) -> bool {
    let mut position = 0;
    while let Some(length) = body
        .get(position + 4..position + HEADER)
        .and_then(|_| u32_at(body, position + 4).ok())
    {
        position += HEADER + length;
    }
    position == body.len()
}

fn push_paragraphs(markdown: &mut String, text: &str) {
    text.split(['\r', '\u{b}'])
        .for_each(|paragraph| push_block(markdown, Kind::Paragraph, paragraph));
}
