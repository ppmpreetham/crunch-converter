use std::ops::RangeInclusive;

use crunch_core::BoxError;

use super::encoding::Encoding;
use super::stream;
use super::zone::Zone;
use crate::markdown::{Kind, push_block};

const STREAM: &str = "StarWriterDocument";
const SIGNATURE: &[u8] = b"SW";
const HEADER_TAIL: &[u8] = b"HDR\0";
const HEADER_SIZE: usize = 7;
const VERSION: usize = 8;
const FILE_FLAGS: usize = 10;
const CHARSET: usize = 44;
const PASSWORD: u16 = 0x0008;
const BAD_FILE: u16 = 0x8000;
const FLAG_ZONE_VERSION: u16 = 5;
const POOL_IDS_VERSION: u16 = 3;
const POOL: u8 = b'!';
const CONTENTS: u8 = b'N';
const TEXT: u8 = b'T';
const TABLE: u8 = b'E';
const LINE: u8 = b'L';
const BOX: u8 = b't';
const SECTION: u8 = b'I';
const ATTRIBUTE: u8 = b'A';
const END: u8 = b'Z';
const HAS_BEGIN: u8 = 0x10;
const HAS_END: u8 = 0x20;
const PLACEHOLDERS: RangeInclusive<u16> = 0x3000..=0x3006;
const HARD_BLANK: u16 = 0x3004;
const HEADINGS: RangeInclusive<u16> = 0x080a..=0x0813;
const HEADING_BASE: u16 = 0x0809;
const HEADING_NAMES: [&str; 2] = ["Heading ", "\u{dc}berschrift "];
const MAX_DEPTH: usize = 32;

struct Writer {
    version: u16,
    encoding: Encoding,
    pool: Vec<(u16, String)>,
    markdown: String,
}

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let data = stream(input, &[STREAM])?;
    if !data.starts_with(SIGNATURE) || data.get(3..7) != Some(HEADER_TAIL) {
        return Err("the StarWriter header is missing".into());
    }
    let mut zone = Zone::new(&data);
    zone.seek(VERSION)?;
    let version = zone.u16()?;
    zone.seek(FILE_FLAGS)?;
    if zone.u16()? & (PASSWORD | BAD_FILE) != 0 {
        return Err("the StarWriter document is password protected or damaged".into());
    }
    let charset = data.get(CHARSET).copied().unwrap_or_default();
    let header = usize::from(*data.get(HEADER_SIZE).ok_or("the header is truncated")?);
    zone.seek(8 + header)?;
    let mut writer = Writer {
        version,
        encoding: Encoding::from_id(u16::from(charset)),
        pool: Vec::new(),
        markdown: String::new(),
    };
    while zone.before(data.len(), 4) {
        match zone.peek() {
            Some(POOL) => writer.pool(&mut zone)?,
            Some(CONTENTS) => writer.contents(&mut zone, 0)?,
            Some(END) => break,
            _ => skip(&mut zone)?,
        }
    }
    Ok(writer.markdown)
}

fn skip(zone: &mut Zone<'_>) -> Result<(), BoxError> {
    let (_, end) = zone.writer_record()?;
    zone.seek(end)
}

impl Writer {
    fn pool(&mut self, zone: &mut Zone<'_>) -> Result<(), BoxError> {
        let (_, end) = zone.writer_record()?;
        let with_ids = self.version >= POOL_IDS_VERSION;
        let encoding = if with_ids {
            Encoding::from_id(u16::from(zone.u8()?))
        } else {
            self.encoding
        };
        let count = zone.u16()?;
        self.pool = (0..count)
            .map(|_| {
                let id = if with_ids { zone.u16()? } else { u16::MAX };
                Ok((id, encoding.decode(zone.raw_string()?)))
            })
            .collect::<Result<_, BoxError>>()?;
        zone.seek(end)
    }

    fn contents(&mut self, zone: &mut Zone<'_>, depth: usize) -> Result<(), BoxError> {
        if depth > MAX_DEPTH {
            return Err("the StarWriter document is nested too deeply".into());
        }
        let (_, end) = zone.writer_record()?;
        if self.version >= FLAG_ZONE_VERSION {
            let (_, flags_end) = zone.flag_zone()?;
            zone.seek(flags_end)?;
        } else {
            zone.u16()?;
        }
        while zone.before(end, 4) {
            match zone.peek() {
                Some(TEXT) => self.text(zone)?,
                Some(TABLE | LINE | BOX | SECTION) => self.container(zone, depth + 1)?,
                _ => skip(zone)?,
            }
        }
        zone.seek(end)
    }

    fn container(&mut self, zone: &mut Zone<'_>, depth: usize) -> Result<(), BoxError> {
        if depth > MAX_DEPTH {
            return Err("the StarWriter document is nested too deeply".into());
        }
        let (kind, end) = zone.writer_record()?;
        if kind == SECTION {
            zone.raw_string()?;
            zone.raw_string()?;
        }
        let (_, flags_end) = zone.flag_zone()?;
        zone.seek(flags_end)?;
        while zone.before(end, 4) {
            match (kind, zone.peek()) {
                (BOX | SECTION, Some(CONTENTS)) => self.contents(zone, depth + 1)?,
                (TABLE | BOX, Some(LINE)) | (LINE, Some(BOX)) => self.container(zone, depth + 1)?,
                _ => skip(zone)?,
            }
        }
        zone.seek(end)
    }

    fn text(&mut self, zone: &mut Zone<'_>) -> Result<(), BoxError> {
        let (_, end) = zone.writer_record()?;
        let (_, flags_end) = zone.flag_zone()?;
        let style = zone.u16()?;
        zone.seek(flags_end)?;
        let raw = zone.raw_string()?;
        let mut placeholders = Vec::new();
        while zone.before(end, 4) {
            let (kind, record_end) = zone.writer_record()?;
            if kind == ATTRIBUTE
                && let Some(placeholder) = placeholder(zone)?
            {
                placeholders.push(placeholder);
            }
            zone.seek(record_end)?;
        }
        zone.seek(end)?;
        placeholders.sort_unstable();
        let text = decode(raw, &placeholders, self.encoding);
        let kind = self.kind(style);
        push_block(&mut self.markdown, kind, &text);
        Ok(())
    }

    fn kind(&self, style: u16) -> Kind {
        let Some((id, name)) = self.pool.get(usize::from(style)) else {
            return Kind::Paragraph;
        };
        if HEADINGS.contains(id) {
            return Kind::Heading(u8::try_from(id - HEADING_BASE).unwrap_or(6).min(6));
        }
        HEADING_NAMES
            .iter()
            .find_map(|prefix| name.strip_prefix(prefix)?.trim().parse::<u8>().ok())
            .map_or(Kind::Paragraph, |level| Kind::Heading(level.clamp(1, 6)))
    }
}

fn placeholder(zone: &mut Zone<'_>) -> Result<Option<(usize, u16)>, BoxError> {
    let (flags, _) = zone.flag_zone()?;
    let which = zone.u16()?;
    zone.u16()?;
    let begin = if flags & HAS_BEGIN == 0 {
        None
    } else {
        Some(usize::from(zone.u16()?))
    };
    let single = flags & HAS_END == 0;
    Ok(begin
        .filter(|_| single && PLACEHOLDERS.contains(&which))
        .map(|begin| (begin, which)))
}

fn decode(raw: &[u8], placeholders: &[(usize, u16)], encoding: Encoding) -> String {
    let mut text = String::new();
    let mut segment = 0;
    placeholders
        .iter()
        .filter(|(index, _)| *index < raw.len())
        .for_each(|&(index, which)| {
            if index >= segment {
                text.push_str(&encoding.decode(raw.get(segment..index).unwrap_or_default()));
                segment = index + 1;
                if which == HARD_BLANK {
                    text.push('\u{a0}');
                }
            }
        });
    text.push_str(&encoding.decode(raw.get(segment..).unwrap_or_default()));
    text.chars()
        .filter(|&character| character == '\t' || character == '\n' || !character.is_control())
        .collect()
}
