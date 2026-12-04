use std::collections::{HashMap, HashSet};

use crunch_core::BoxError;

use super::binary::{byte, le16, le32, le64, slice, within};
use super::codec::zlib;
use crate::markup::{self, Markup};

const MAGIC: &[u8] = b"L\0R\0F\0";
const XOR_KEY: usize = 0x0a;
const OBJECT_COUNT: usize = 0x10;
const OBJECT_INDEX: usize = 0x18;
const INDEX_ENTRY: usize = 16;
const TAG_MARKER: u8 = 0xf5;
const OBJECT_START: u8 = 0x00;
const OBJECT_END: u8 = 0x01;
const LINK: u8 = 0x03;
const STREAM_SIZE: u8 = 0x04;
const STREAM_START: u8 = 0x05;
const STREAM_FLAGS: u8 = 0x54;
const PAGE_LIST: u8 = 0x5c;
const TEXT: u8 = 0xcc;
const PARAGRAPH_START: u8 = 0xa1;
const PARAGRAPH_END: u8 = 0xa2;
const LINE_BREAK: u8 = 0xd2;
const SCRAMBLED: usize = 0x200;
const COMPRESSED: usize = 0x100;
const MAX_KEY: usize = 0xf0;
const KEY_BASE: usize = 0x0f;
const SHORT_SCRAMBLE: usize = 0x400;
const PAGE_TREE: usize = 0x01;
const PAGE: usize = 0x02;
const BLOCK: usize = 0x06;
const TEXT_OBJECT: usize = 0x0a;
const SIMPLE_TEXT: usize = 0x1d;
const BINARY_OBJECTS: [usize; 3] = [0x11, 0x17, 0x19];

#[derive(Clone, Copy)]
enum Size {
    Fixed(usize),
    List,
    Text,
    Ruby,
}

#[derive(Default)]
struct Object {
    kind: usize,
    pages: Vec<usize>,
    stream: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Container {
    Paragraph,
    Italic,
    Superscript,
    Subscript,
    Other,
}

const FIXED_SIZES: [(usize, &[(u8, u8)]); 8] = [
    (6, &[(0x00, 0x00), (0x29, 0x29), (0xf9, 0xf9)]),
    (
        0,
        &[
            (0x01, 0x01),
            (0x05, 0x06),
            (0x4d, 0x4d),
            (0x62, 0x6b),
            (0x6e, 0x6e),
            (0x71, 0x72),
            (0x81, 0x82),
            (0xa2, 0xa2),
            (0xa6, 0xa6),
            (0xa8, 0xae),
            (0xb1, 0xbe),
            (0xc1, 0xc2),
            (0xc4, 0xc4),
            (0xc7, 0xc7),
            (0xc9, 0xc9),
            (0xd2, 0xd2),
            (0xd6, 0xd6),
        ],
    ),
    (
        4,
        &[
            (0x02, 0x04),
            (0x07, 0x0a),
            (0x17, 0x18),
            (0x2d, 0x2d),
            (0x34, 0x34),
            (0x37, 0x37),
            (0x44, 0x45),
            (0x4b, 0x4c),
            (0x53, 0x53),
            (0x5b, 0x5b),
            (0x7b, 0x7c),
            (0xa1, 0xa1),
            (0xa7, 0xa7),
            (0xd8, 0xd8),
            (0xf2, 0xf3),
            (0xf5, 0xf8),
        ],
    ),
    (
        2,
        &[
            (0x0d, 0x0e),
            (0x11, 0x15),
            (0x19, 0x1e),
            (0x21, 0x28),
            (0x2a, 0x2c),
            (0x2e, 0x2e),
            (0x31, 0x33),
            (0x35, 0x36),
            (0x38, 0x3a),
            (0x3c, 0x3e),
            (0x41, 0x42),
            (0x46, 0x48),
            (0x51, 0x52),
            (0x54, 0x54),
            (0x56, 0x58),
            (0x5e, 0x5e),
            (0x61, 0x61),
            (0x6d, 0x6d),
            (0x75, 0x77),
            (0x79, 0x7a),
            (0xc3, 0xc3),
            (0xc5, 0xc6),
            (0xc8, 0xc8),
            (0xca, 0xca),
            (0xcc, 0xcc),
            (0xd4, 0xd4),
            (0xda, 0xdd),
            (0xf1, 0xf1),
            (0xf4, 0xf4),
        ],
    ),
    (8, &[(0x49, 0x4a), (0x6c, 0x6c), (0xd9, 0xd9)]),
    (12, &[(0x4e, 0x4e), (0xd1, 0xd1)]),
    (10, &[(0x73, 0x73)]),
    (14, &[(0xd7, 0xd7)]),
];

fn size(id: u8) -> Option<Size> {
    match id {
        0x0b | 0x5c => Some(Size::List),
        0x16 | 0x55 | 0x59..=0x5a | 0x5d => Some(Size::Text),
        0x78 => Some(Size::Ruby),
        _ => FIXED_SIZES
            .iter()
            .find(|(_, ranges)| {
                ranges
                    .iter()
                    .any(|&(first, last)| (first..=last).contains(&id))
            })
            .map(|&(length, _)| Size::Fixed(length)),
    }
}

fn is_text_tag(id: u8) -> bool {
    matches!(
        id,
        0x11..=0x1e
            | 0x3c..=0x3e
            | 0x75..=0x7a
            | 0x81..=0x82
            | 0xa1..=0xa2
            | 0xa7..=0xae
            | 0xb1..=0xbe
            | 0xc1..=0xc4
            | 0xc6..=0xc7
            | 0xca
            | 0xcc
            | 0xd1..=0xd2
            | 0xdd
            | 0xf1..=0xf2
    )
}

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    if !input.starts_with(MAGIC) {
        return Err("the file has no LRF header".into());
    }
    let objects = objects(input)?;
    let lookup: HashMap<usize, &Object> =
        objects.iter().map(|(id, object)| (*id, object)).collect();
    let find = |id: &usize, kinds: &[usize]| {
        lookup
            .get(id)
            .copied()
            .filter(|object| kinds.contains(&object.kind))
    };
    let mut seen = HashSet::new();
    let mut html = String::new();
    objects
        .iter()
        .filter(|(_, object)| object.kind == PAGE_TREE)
        .flat_map(|(_, tree)| &tree.pages)
        .filter_map(|page| find(page, &[PAGE]))
        .flat_map(|page| links(&page.stream))
        .filter_map(|block| find(&block, &[BLOCK]))
        .filter_map(|block| links(&block.stream).first().copied())
        .filter(|&id| seen.insert(id))
        .filter_map(|id| find(&id, &[TEXT_OBJECT, SIMPLE_TEXT]))
        .try_for_each(|text| {
            html.push_str("<div>");
            html.push_str(&text_html(&text.stream)?);
            html.push_str("</div>\n");
            Ok::<_, BoxError>(())
        })?;
    markup::read(&html, Markup::Html)
}

fn objects(input: &[u8]) -> Result<Vec<(usize, Object)>, BoxError> {
    let key = le16(input, XOR_KEY)?;
    let count = le64(input, OBJECT_COUNT)?.min(input.len() / INDEX_ENTRY);
    let index = within(input, le64(input, OBJECT_INDEX)?)?;
    (0..count)
        .map(|entry| {
            let at = index + entry * INDEX_ENTRY;
            let (id, offset, size) = (le32(input, at)?, le32(input, at + 4)?, le32(input, at + 8)?);
            Ok((id, object(slice(input, offset, size)?, key)?))
        })
        .collect()
}

fn object(bytes: &[u8], key: usize) -> Result<Object, BoxError> {
    let mut position = 0;
    let (id, contents) = tag(bytes, &mut position)?;
    if id != OBJECT_START {
        return Err("the LRF object is invalid".into());
    }
    let mut object = Object {
        kind: le16(contents, 4)?,
        ..Object::default()
    };
    let (mut flags, mut length) = (0, 0);
    while position < bytes.len() {
        let (id, contents) = tag(bytes, &mut position)?;
        match id {
            OBJECT_END => break,
            STREAM_FLAGS => flags = le16(contents, 0)?,
            STREAM_SIZE => length = le32(contents, 0)?,
            PAGE_LIST => object.pages = words(contents),
            STREAM_START => {
                let raw = slice(bytes, position, length)?;
                position += length;
                object.stream = stream(raw, flags, key, object.kind)?;
            }
            _ => {}
        }
    }
    Ok(object)
}

fn stream(raw: &[u8], flags: usize, key: usize, kind: usize) -> Result<Vec<u8>, BoxError> {
    let mut data = raw.to_vec();
    if flags & SCRAMBLED != 0 {
        let key = match key & 0xff {
            0 => 0,
            value if value <= MAX_KEY => data.len() % value + KEY_BASE,
            _ => 0,
        };
        let limit = if BINARY_OBJECTS.contains(&kind) {
            data.len().min(SHORT_SCRAMBLE)
        } else {
            data.len()
        };
        let key = u8::try_from(key)?;
        data.iter_mut().take(limit).for_each(|byte| *byte ^= key);
    }
    if flags & COMPRESSED != 0 {
        data = zlib::inflate(slice(&data, 4, data.len().saturating_sub(4))?)?;
    }
    Ok(data)
}

fn tag<'a>(bytes: &'a [u8], position: &mut usize) -> Result<(u8, &'a [u8]), BoxError> {
    let id = byte(bytes, *position)?;
    if byte(bytes, *position + 1)? != TAG_MARKER {
        return Err("the LRF tag is invalid".into());
    }
    let start = *position + 2;
    let (offset, length) = match size(id).ok_or("the LRF tag is unknown")? {
        Size::Fixed(length) => (0, length),
        Size::List => (2, le16(bytes, start)? * 4),
        Size::Text => (2, le16(bytes, start)?),
        Size::Ruby => {
            let mut inner = start + 4;
            tag(bytes, &mut inner)?;
            (0, inner + 2 - start)
        }
    };
    let contents = slice(bytes, start + offset, length)?;
    *position = start + offset + length;
    Ok((id, contents))
}

fn words(contents: &[u8]) -> Vec<usize> {
    contents
        .as_chunks::<4>()
        .0
        .iter()
        .filter_map(|word| usize::try_from(u32::from_le_bytes(*word)).ok())
        .collect()
}

fn links(stream: &[u8]) -> Vec<usize> {
    let mut position = 0;
    let mut links = Vec::new();
    while let Ok((id, contents)) = tag(stream, &mut position) {
        if id == LINK
            && let Ok(link) = le32(contents, 0)
        {
            links.push(link);
        }
    }
    links
}

fn next_tag(stream: &[u8], from: usize) -> Option<usize> {
    (from + 1..stream.len())
        .filter(|&index| stream.get(index) == Some(&TAG_MARKER))
        .map(|index| index - 1)
        .find(|&start| {
            let mut probe = start;
            stream.get(start).copied().is_some_and(is_text_tag) && tag(stream, &mut probe).is_ok()
        })
}

fn text_html(stream: &[u8]) -> Result<String, BoxError> {
    let mut html = String::new();
    let mut open: Vec<Container> = Vec::new();
    let mut position = 0;
    while position < stream.len() {
        let start = next_tag(stream, position).unwrap_or(stream.len());
        push_text(&mut html, stream.get(position..start).unwrap_or_default());
        position = start;
        if position >= stream.len() {
            break;
        }
        let (id, contents) = tag(stream, &mut position)?;
        match id {
            TEXT => {
                let length = le16(contents, 0)?;
                push_text(&mut html, slice(stream, position, length)?);
                position += length;
            }
            _ => apply(&mut html, &mut open, id),
        }
    }
    open.iter()
        .rev()
        .for_each(|container| html.push_str(close(*container)));
    Ok(html)
}

fn apply(html: &mut String, open: &mut Vec<Container>, id: u8) {
    let container = match id {
        PARAGRAPH_START => Container::Paragraph,
        0x81 => Container::Italic,
        0xb7 => Container::Superscript,
        0xb9 => Container::Subscript,
        0xa7 | 0xa9 | 0xab | 0xad | 0xb1 | 0xb3 | 0xb5 | 0xbb | 0xbd | 0xc1 | 0xc3 | 0xc6 => {
            Container::Other
        }
        PARAGRAPH_END => {
            if let Some(index) = open
                .iter()
                .rposition(|&container| container == Container::Paragraph)
            {
                open.drain(index..)
                    .rev()
                    .for_each(|container| html.push_str(close(container)));
            }
            return;
        }
        0x82 | 0xa8 | 0xaa | 0xac | 0xae | 0xb2 | 0xb4 | 0xb6 | 0xb8 | 0xba | 0xbc | 0xbe
        | 0xc2 | 0xc4 | 0xc7 => {
            if open
                .last()
                .is_some_and(|&container| container != Container::Paragraph)
                && let Some(container) = open.pop()
            {
                html.push_str(close(container));
            }
            return;
        }
        LINE_BREAK => {
            html.push_str("<br>");
            return;
        }
        _ => return,
    };
    html.push_str(match container {
        Container::Paragraph => "<p>",
        Container::Italic => "<i>",
        Container::Superscript => "<sup>",
        Container::Subscript => "<sub>",
        Container::Other => "",
    });
    open.push(container);
}

fn close(container: Container) -> &'static str {
    match container {
        Container::Paragraph => "</p>",
        Container::Italic => "</i>",
        Container::Superscript => "</sup>",
        Container::Subscript => "</sub>",
        Container::Other => "",
    }
}

fn push_text(html: &mut String, bytes: &[u8]) {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16_lossy(&units)
        .chars()
        .for_each(|character| match character {
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '\0' => {}
            _ => html.push(character),
        });
}
