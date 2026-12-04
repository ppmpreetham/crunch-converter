use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use crunch_core::BoxError;

use crate::config::MAX_PARTS;
use crate::ebook::codec::windows1252;
use crate::markdown::{Kind, push_block};

const MAGIC: &[u8] = b"WordPro\0";
const OBJECTS: usize = 0x10;
const FILE_REVISION: usize = 0x30;
const ROOT_INDEX: usize = 0x3e;
const OLDEST_REVISION: u16 = 0x0b;
const MAX_INDEX_DEPTH: usize = 8;
const ROOT_LEAF: u16 = 0xfffb;
const ROOT_NODE: u16 = 0xfffc;
const NODE: u16 = 0xfffd;
const LEAF: u16 = 0xfffe;
const PARAGRAPH: u16 = 0;
const STORY: u16 = 13;
const HEADER_LAYOUT: u16 = 139;
const FOOTER_LAYOUT: u16 = 140;
const PAGE_LAYOUT: u16 = 143;
const CONTINUED_LAYOUTS: [u16; 2] = [145, 146];
const VERSION_BITS: u8 = 0x03;
const REFCOUNT_BITS: u8 = 0x0c;
const SIZE_BITS: u8 = 0x30;
const HAS_PREVIOUS_OFFSET: u8 = 0x40;
const COMPRESSED: u8 = 0x80;
const RUN_BITS: u8 = 0xc0;
const RUN_LENGTH: u8 = 0x3f;
const ZERO_RUN: u8 = 0x00;
const ZEROS_THEN_BYTES: u8 = 0x40;
const ZERO_THEN_BYTES: u8 = 0x80;
const SIMPLE_PARAGRAPH: u8 = 0x01;
const NOTIFY_PARAGRAPH: u8 = 0x02;
const PARAGRAPH_HINTS: usize = 8;
const FRIB_TYPE: u8 = 0x3f;
const FRIB_MODIFIED: u8 = 0x80;
const FRIB_END: u8 = 0;
const FRIB_TEXT: u8 = 2;
const FRIB_TAB: u8 = 4;
const FRIB_LINE_BREAK: u8 = 9;
const FRIB_HARD_SPACE: u8 = 10;
const FRIB_UNICODE: [u8; 3] = [13, 14, 15];
const FRIB_EDITOR_ONLY: u8 = 30;
const EXPANDED_ID: u8 = 255;
const NULL: Id = Id(0, 0);
const TRUNCATED: &str = "the Word Pro object is truncated";
const TITLE: &str = "Title";
const HEADING: &str = "Heading";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Id(u32, u16);

struct Cursor<'a, 't> {
    bytes: &'a [u8],
    position: usize,
    times: &'t [u32],
}

struct Document<'a> {
    input: &'a [u8],
    offsets: BTreeMap<Id, usize>,
    times: Vec<u32>,
}

struct Object<'a> {
    tag: u16,
    id: Id,
    data: Cow<'a, [u8]>,
}

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    if !input.starts_with(MAGIC) {
        return Err("the file is not a Word Pro document".into());
    }
    if Cursor::at(input, &[], FILE_REVISION).u16()? < OLDEST_REVISION {
        return Err("Word Pro 96 documents are not supported".into());
    }
    let root = usize::try_from(Cursor::at(input, &[], ROOT_INDEX).u32()?)?;
    let document = Document::open(input, root)?;
    let mut stories: Vec<(bool, Id)> = document
        .ids_tagged(STORY)
        .filter_map(|id| {
            let layout = document.story_layout(id).ok()?;
            let tag = document.tag(layout)?;
            let hidden =
                tag == HEADER_LAYOUT || tag == FOOTER_LAYOUT || CONTINUED_LAYOUTS.contains(&tag);
            (!hidden).then_some((tag != PAGE_LAYOUT, id))
        })
        .collect();
    stories.sort();
    let mut markdown = String::new();
    for (_, story) in stories {
        document.push_story(story, &mut markdown);
    }
    Ok(markdown)
}

impl<'a> Document<'a> {
    fn open(input: &'a [u8], root: usize) -> Result<Self, BoxError> {
        let mut document = Self {
            input,
            offsets: BTreeMap::new(),
            times: Vec::new(),
        };
        let index = document.object(root)?;
        let mut cursor = Cursor::new(&index.data, &[]);
        let children = match index.tag {
            ROOT_LEAF => {
                document.keys(&mut cursor)?;
                Vec::new()
            }
            ROOT_NODE => document.node(&mut cursor)?,
            _ => return Err("the Word Pro object index is missing".into()),
        };
        let count = cursor.u16()?;
        document.times = (0..count).map(|_| cursor.u32()).collect::<Result<_, _>>()?;
        children
            .into_iter()
            .try_for_each(|child| document.branch(child, 1))?;
        Ok(document)
    }

    fn branch(&mut self, offset: usize, depth: usize) -> Result<(), BoxError> {
        if depth > MAX_INDEX_DEPTH {
            return Err("the Word Pro object index is too deep".into());
        }
        let index = self.object(offset)?;
        let mut cursor = Cursor::new(&index.data, &[]);
        match index.tag {
            LEAF => self.keys(&mut cursor).map(|_| ()),
            NODE => self
                .node(&mut cursor)?
                .into_iter()
                .try_for_each(|child| self.branch(child, depth + 1)),
            _ => Err("the Word Pro object index is damaged".into()),
        }
    }

    fn keys(&mut self, cursor: &mut Cursor<'_, '_>) -> Result<usize, BoxError> {
        let count = usize::from(cursor.u16()?);
        let mut ids = Vec::with_capacity(count);
        for _ in 0..count {
            let id = match ids.last() {
                Some(&previous) => cursor.compressed(previous)?,
                None => cursor.id()?,
            };
            ids.push(id);
        }
        for id in ids {
            let offset = usize::try_from(cursor.u32()?)?;
            self.offsets.insert(id, offset);
        }
        Ok(count)
    }

    fn node(&mut self, cursor: &mut Cursor<'_, '_>) -> Result<Vec<usize>, BoxError> {
        let count = self.keys(cursor)?;
        if count == 0 {
            return Ok(Vec::new());
        }
        (0..=count)
            .map(|_| Ok(usize::try_from(cursor.u32()?)?))
            .collect()
    }

    fn object(&self, offset: usize) -> Result<Object<'a>, BoxError> {
        let start = OBJECTS
            .checked_add(offset)
            .ok_or("the Word Pro object offset is invalid")?;
        let mut cursor = Cursor::at(self.input, &self.times, start);
        let tag = cursor.u16()?;
        let flags = cursor.u8()?;
        let id = cursor.indexed()?;
        cursor.skip(match flags & VERSION_BITS {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => 4,
        })?;
        cursor.skip(match flags & REFCOUNT_BITS {
            0 => 0,
            0x04 => 1,
            0x08 => 2,
            _ => 4,
        })?;
        if flags & HAS_PREVIOUS_OFFSET != 0 {
            cursor.skip(4)?;
        }
        let size = match flags & SIZE_BITS {
            0x10 => usize::from(cursor.u8()?),
            0x20 => usize::from(cursor.u16()?),
            _ => usize::try_from(cursor.u32()?)?,
        };
        let data = cursor.take(size)?;
        let data = if flags & COMPRESSED == 0 {
            Cow::Borrowed(data)
        } else {
            Cow::Owned(decompress(data)?)
        };
        Ok(Object { tag, id, data })
    }

    fn find(&self, id: Id) -> Option<Object<'a>> {
        let object = self.object(*self.offsets.get(&id)?).ok()?;
        (object.id == id).then_some(object)
    }

    fn ids_tagged(&self, tag: u16) -> impl Iterator<Item = Id> + '_ {
        self.offsets
            .keys()
            .copied()
            .filter(move |&id| self.tag(id) == Some(tag))
    }

    fn tag(&self, id: Id) -> Option<u16> {
        self.find(id).map(|object| object.tag)
    }

    fn story_layout(&self, story: Id) -> Result<Id, BoxError> {
        let object = self.find(story).ok_or(TRUNCATED)?;
        let mut cursor = Cursor::new(&object.data, &self.times);
        cursor.named_list()?;
        cursor.indexed()
    }

    fn first_paragraph(&self, story: Id) -> Result<Id, BoxError> {
        let object = self.find(story).ok_or(TRUNCATED)?;
        let mut cursor = Cursor::new(&object.data, &self.times);
        cursor.named_list()?;
        cursor.indexed()?;
        cursor.optional_tail()?;
        cursor.extra()?;
        cursor.u16()?;
        cursor.atom()?;
        cursor.indexed()?;
        cursor.indexed()?;
        if cursor.u8()? != 0 {
            cursor.indexed()?;
            cursor.extra()?;
        }
        cursor.extra()?;
        cursor.indexed()
    }

    fn push_story(&self, story: Id, markdown: &mut String) {
        let mut next = self.first_paragraph(story).unwrap_or(NULL);
        let mut seen = HashSet::new();
        while next != NULL && seen.len() < MAX_PARTS && seen.insert(next) {
            let Some((following, kind, text)) = self.paragraph(next) else {
                return;
            };
            push_block(markdown, kind, &text);
            next = following;
        }
    }

    fn paragraph(&self, id: Id) -> Option<(Id, Kind, String)> {
        let object = self.find(id)?;
        if object.tag != PARAGRAPH {
            return None;
        }
        let mut cursor = Cursor::new(&object.data, &self.times);
        let next = cursor.indexed().ok()?;
        let (style, text) = cursor.paragraph_body().ok()?;
        Some((next, self.style_kind(style), text))
    }

    fn style_kind(&self, style: Id) -> Kind {
        self.find(style)
            .and_then(|object| {
                let mut cursor = Cursor::new(&object.data, &self.times);
                cursor.named_list().ok()
            })
            .map_or(Kind::Paragraph, |name| classify(&name))
    }
}

impl<'a, 't> Cursor<'a, 't> {
    fn new(bytes: &'a [u8], times: &'t [u32]) -> Self {
        Self::at(bytes, times, 0)
    }

    fn at(bytes: &'a [u8], times: &'t [u32], position: usize) -> Self {
        Self {
            bytes,
            position,
            times,
        }
    }

    fn is_done(&self) -> bool {
        self.position >= self.bytes.len()
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8], BoxError> {
        let end = self.position.checked_add(length).ok_or(TRUNCATED)?;
        let bytes = self.bytes.get(self.position..end).ok_or(TRUNCATED)?;
        self.position = end;
        Ok(bytes)
    }

    fn skip(&mut self, length: usize) -> Result<(), BoxError> {
        self.take(length).map(|_| ())
    }

    fn u8(&mut self) -> Result<u8, BoxError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, BoxError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }

    fn u32(&mut self) -> Result<u32, BoxError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn id(&mut self) -> Result<Id, BoxError> {
        Ok(Id(self.u32()?, self.u16()?))
    }

    fn indexed(&mut self) -> Result<Id, BoxError> {
        let index = usize::from(self.u8()?);
        let low = match index.checked_sub(1) {
            Some(slot) => *self
                .times
                .get(slot)
                .ok_or("a Word Pro object id is invalid")?,
            None => self.u32()?,
        };
        Ok(Id(low, self.u16()?))
    }

    fn compressed(&mut self, previous: Id) -> Result<Id, BoxError> {
        let difference = self.u8()?;
        if difference == EXPANDED_ID {
            return self.id();
        }
        let high = previous
            .1
            .checked_add(u16::from(difference) + 1)
            .ok_or("a Word Pro object id is invalid")?;
        Ok(Id(previous.0, high))
    }

    fn optional_tail(&mut self) -> Result<(), BoxError> {
        if self.indexed()? != NULL {
            self.indexed()?;
        }
        Ok(())
    }

    fn named_list(&mut self) -> Result<String, BoxError> {
        self.indexed()?;
        self.indexed()?;
        self.optional_tail()?;
        self.indexed()?;
        self.atom()
    }

    fn atom(&mut self) -> Result<String, BoxError> {
        let size = usize::from(self.u16()?);
        let length = self.u16()?;
        if length == 0 || size < 2 {
            return Ok(String::new());
        }
        Ok(decode(self.take(size - 2)?))
    }

    fn extra(&mut self) -> Result<(), BoxError> {
        while self.u16()? != 0 {}
        Ok(())
    }

    fn paragraph_body(&mut self) -> Result<(Id, String), BoxError> {
        self.indexed()?;
        let flags = self.u8()?;
        let simple = flags & SIMPLE_PARAGRAPH != 0;
        if !simple {
            self.u32()?;
            if flags & NOTIFY_PARAGRAPH != 0 {
                self.indexed()?;
                self.extra()?;
                self.indexed()?;
                self.extra()?;
            }
        }
        self.u16()?;
        let style = self.indexed()?;
        if !simple {
            self.skip(PARAGRAPH_HINTS)?;
        }
        self.indexed()?;
        if !simple {
            self.u16()?;
        }
        Ok((style, self.fribs()?))
    }

    fn fribs(&mut self) -> Result<String, BoxError> {
        let mut text = String::new();
        loop {
            let tag = self.u8()?;
            let kind = tag & FRIB_TYPE;
            if kind == FRIB_END {
                return Ok(text);
            }
            self.u8()?;
            if kind == FRIB_EDITOR_ONLY {
                continue;
            }
            if tag & FRIB_MODIFIED != 0 {
                while self.u8()? != 0 {
                    let length = usize::from(self.u8()?);
                    self.skip(length)?;
                }
            }
            let length = usize::from(self.u16()?);
            let payload = self.take(length)?;
            match kind {
                FRIB_TEXT => text.push_str(&decode(payload)),
                kind if FRIB_UNICODE.contains(&kind) => text.push_str(&decode(payload)),
                FRIB_TAB => text.push('\t'),
                FRIB_LINE_BREAK => text.push('\n'),
                FRIB_HARD_SPACE => text.push('\u{a0}'),
                _ => {}
            }
        }
    }
}

fn decompress(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    let mut output = Vec::with_capacity(input.len() * 2);
    let mut cursor = Cursor::new(input, &[]);
    while !cursor.is_done() {
        let control = cursor.u8()?;
        let run = usize::from(control & RUN_LENGTH) + 1;
        match control & RUN_BITS {
            ZERO_RUN => output.resize(output.len() + run, 0),
            ZEROS_THEN_BYTES => {
                let zeros = usize::from((control >> 3) & 0x07) + 1;
                output.resize(output.len() + zeros, 0);
                output.extend_from_slice(cursor.take(usize::from(control & 0x07) + 1)?);
            }
            ZERO_THEN_BYTES => {
                output.push(0);
                output.extend_from_slice(cursor.take(run)?);
            }
            _ => output.extend_from_slice(cursor.take(run)?),
        }
    }
    Ok(output)
}

fn decode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        if byte != 0 {
            text.push(windows1252::character(byte));
            continue;
        }
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .take_while(|&unit| unit != 0)
            .collect();
        rest = rest.get((units.len() + 1) * 2..).unwrap_or_default();
        text.extend(
            char::decode_utf16(units).map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER)),
        );
    }
    text
}

fn classify(name: &str) -> Kind {
    if name == TITLE {
        return Kind::Heading(1);
    }
    name.strip_prefix(HEADING)
        .and_then(|level| level.trim().parse().ok())
        .map_or(Kind::Paragraph, Kind::Heading)
}
