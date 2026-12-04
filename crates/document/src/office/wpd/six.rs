use super::charset::{extended, international};
use super::text::Text;
use super::u16_le;
use crate::markdown::Kind;

const FIRST_FIXED: u8 = 0xf0;
const FIXED_SIZES: [usize; 15] = [4, 5, 3, 3, 3, 3, 4, 4, 4, 5, 5, 6, 6, 8, 8];
const EXTENDED_CHARACTER: u8 = 0xf0;
const UNDO: u8 = 0xf1;
const UNDO_START: u8 = 0;
const UNDO_END: u8 = 1;
const END_OF_LINE: u8 = 0xd0;
const CHARACTER: u8 = 0xd4;
const NOTE: u8 = 0xd7;
const STYLE: u8 = 0xdd;
const TAB: u8 = 0xe0;
const HAS_PREFIXES: u8 = 0x80;
const IGNORE_FUNCTION: u8 = 0x40;
const NUMBER_ON: u8 = 0x32;
const NUMBER_OFF: u8 = 0x33;
const FOOTNOTE_STYLES: [u8; 2] = [36, 37];
const INDEX_POINTER: usize = 14;
const MIN_INDEX: usize = 16;
const INDEX_COUNT: usize = 2;
const INDEX_ENTRIES: usize = 14;
const ENTRY_SIZE: usize = 14;
const ENTRY_DATA_SIZE: usize = 6;
const ENTRY_DATA_OFFSET: usize = 10;
const HEADING: &[u8] = b"Heading";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Normal,
    Label,
    Body,
    End,
}

struct Group<'a> {
    code: u8,
    sub: u8,
    flags: u8,
    prefixes: Vec<u16>,
    data: &'a [u8],
}

struct Six<'a> {
    file: &'a [u8],
    text: Text,
    style: Style,
    undo: bool,
    note: bool,
    heading: Option<u8>,
}

pub fn read(file: &[u8], body: &[u8]) -> String {
    let mut six = Six {
        file,
        text: Text::default(),
        style: Style::Normal,
        undo: false,
        note: false,
        heading: None,
    };
    let mut position = 0;
    while let Some(&byte) = body.get(position) {
        position += match byte {
            0x01..=0x20 => six.push(international(byte)),
            0x21..=0x7f => six.push(char::from(byte)),
            0x80..=0xcf => six.single(byte),
            0xd0..=0xef => group(body, position).map_or(1, |(size, group)| {
                six.group(&group);
                size
            }),
            FIRST_FIXED..=0xfe => six.fixed(body, position, byte),
            _ => 1,
        };
    }
    let kind = six.paragraph_kind();
    six.text.finish(kind)
}

fn group(body: &[u8], position: usize) -> Option<(usize, Group<'_>)> {
    let code = *body.get(position)?;
    let size = usize::from(u16_le(body, position + 2)?);
    let end = position.checked_add(size)?;
    let consistent = size > 4
        && end <= body.len()
        && u16_le(body, end - 3) == Some(u16::try_from(size).ok()?)
        && body.get(end - 1) == Some(&code);
    if !consistent {
        return None;
    }
    let flags = *body.get(position + 4)?;
    let (prefixes, after) = if flags & HAS_PREFIXES == 0 {
        (Vec::new(), position + 5)
    } else {
        let count = usize::from(*body.get(position + 5)?);
        let prefixes = (0..count)
            .map(|index| u16_le(body, position + 6 + 2 * index))
            .collect::<Option<Vec<_>>>()?;
        (prefixes, position + 6 + 2 * count)
    };
    let data = body
        .get(after + 2..end.saturating_sub(3))
        .unwrap_or_default();
    Some((
        size,
        Group {
            code,
            sub: *body.get(position + 1)?,
            flags,
            prefixes,
            data,
        },
    ))
}

impl Six<'_> {
    fn visible(&self) -> bool {
        !self.undo && !self.note && matches!(self.style, Style::Normal | Style::Body)
    }

    fn push(&mut self, character: char) -> usize {
        if self.visible() {
            self.text.push(character);
        }
        1
    }

    fn single(&mut self, byte: u8) -> usize {
        match byte {
            0x80 | 0xcd..=0xcf => {
                if self.visible() {
                    self.text.space();
                }
            }
            0x81 => {
                self.push('\u{a0}');
            }
            0x84 => {
                self.push('-');
            }
            0xc6 => {
                self.push('\t');
            }
            0x87 | 0xb4..=0xb9 | 0xbd..=0xc5 | 0xc7..=0xcc => self.end_paragraph(),
            _ => {}
        }
        1
    }

    fn fixed(&mut self, body: &[u8], position: usize, code: u8) -> usize {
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
                self.push(extended(charset, first));
            }
            UNDO if first == UNDO_START => self.undo = true,
            UNDO if first == UNDO_END => self.undo = false,
            _ => {}
        }
        size
    }

    fn group(&mut self, group: &Group<'_>) {
        match group.code {
            END_OF_LINE => self.end_of_line(group.sub),
            CHARACTER if group.sub == NUMBER_ON => self.style = Style::Label,
            CHARACTER if group.sub == NUMBER_OFF => self.style = Style::Normal,
            NOTE => self.note = group.sub & 1 == 0,
            STYLE => self.style_group(group),
            TAB if group.flags & IGNORE_FUNCTION == 0 && group.sub >> 3 != 0 => {
                self.push('\t');
            }
            _ => {}
        }
    }

    fn end_of_line(&mut self, sub: u8) {
        match sub {
            0x01..=0x03 | 0x14 => {
                if self.visible() {
                    self.text.space();
                }
            }
            0x0a => {
                self.push('\t');
            }
            _ => self.end_paragraph(),
        }
    }

    fn paragraph_kind(&mut self) -> Kind {
        self.heading.take().map_or(Kind::Paragraph, Kind::Heading)
    }

    fn end_paragraph(&mut self) {
        let kind = self.paragraph_kind();
        self.text.end_paragraph(kind);
    }

    fn style_group(&mut self, group: &Group<'_>) {
        match group.sub {
            0x04 => {
                self.style = Style::Label;
                if let Some(level) = group.prefixes.first().and_then(|&id| self.heading(id)) {
                    self.heading = Some(level);
                }
            }
            0x07 => self.style = Style::Body,
            0x08 => self.style = Style::End,
            0x09 => self.style = Style::Normal,
            0x0a => {
                self.note = group
                    .data
                    .get(2)
                    .is_some_and(|style| FOOTNOTE_STYLES.contains(style));
            }
            0x0b => self.note = false,
            _ => {}
        }
    }

    fn heading(&self, prefix: u16) -> Option<u8> {
        let index = usize::from(u16_le(self.file, INDEX_POINTER)?).max(MIN_INDEX);
        if prefix == 0 || prefix >= u16_le(self.file, index + INDEX_COUNT)? {
            return None;
        }
        let entry = index + INDEX_ENTRIES + ENTRY_SIZE * usize::from(prefix - 1);
        let size = usize::try_from(u32_le(self.file, entry + ENTRY_DATA_SIZE)?).ok()?;
        let offset = usize::try_from(u32_le(self.file, entry + ENTRY_DATA_OFFSET)?).ok()?;
        heading_level(self.file.get(offset..offset.checked_add(size)?)?)
    }
}

fn u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn heading_level(packet: &[u8]) -> Option<u8> {
    let letters: Vec<u8> = packet.iter().copied().filter(|&byte| byte != 0).collect();
    let start = letters
        .windows(HEADING.len())
        .position(|window| window == HEADING)?;
    let level = letters
        .get(start + HEADING.len()..)?
        .iter()
        .find(|&&byte| byte != b' ' && byte != 0x80)
        .filter(|byte| byte.is_ascii_digit())
        .map_or(1, |&digit| digit - b'0');
    Some(level.max(1))
}
