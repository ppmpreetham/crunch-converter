use std::fmt::Write;

use crunch_core::BoxError;

use super::edit::paragraphs;
use super::encoding::Encoding;
use super::zone::Zone;
use super::{decrypt, stream};
use crate::config::MAX_PARTS;
use crate::markdown::{Kind, push_block};

const STREAMS: [&str; 2] = ["StarDrawDocument", "StarDrawDocument3"];
const PLAIN_FIRST_BYTE: u8 = b'D';
const MODEL: &[u8] = b"DrMd";
const PAGE: &[u8] = b"DrPg";
const MASTER_PAGE: &[u8] = b"DrMP";
const OBJECT: &[u8] = b"DrOb";
const END: &[u8] = b"DrXX";
const MASTER_LINK: &[u8] = b"DrMD";
const MASTER_LINKS: &[u8] = b"DrML";
const PAGE_PREFIXES: [&[u8]; 4] = [b"DrLy", b"DrLS", MASTER_LINK, MASTER_LINKS];
const JOE: usize = 4;
const INFO_VERSION: u16 = 11;
const OLD_MODEL_FIELDS: usize = 14;
const OLD_MODEL_STRINGS: usize = 6;
const OLD_PAGE_FIELDS: usize = 26;
const SDR_INVENTOR: &[u8] = b"SVDr";
const GROUP: u16 = 1;
const THUMBNAIL: u16 = 28;
const OUTLINE: u16 = 21;
const TEXT_OBJECTS: [u16; 25] = [
    2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 16, 17, 20, 21, 22, 23, 24, 25, 26, 27, 29, 31, 32,
];
const TEXT_GEOMETRY: usize = 24;
const OUTLINER_SYNCS: [usize; 4] = [0x1234_5678, 0x2234_5678, 0x3234_5678, 0x4234_5678];
const OUTLINER_SINGLE: usize = 4;
const MAX_DEPTH: usize = 32;

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let data = decrypt(stream(input, &STREAMS)?, 0, PLAIN_FIRST_BYTE);
    let mut zone = Zone::new(&data);
    let (magic, version, _) = zone.drawing_header()?;
    if magic != MODEL {
        return Err("the StarDraw model header is missing".into());
    }
    let model_end = zone.compat_record()?;
    let encoding = model_info(&mut zone, version)?;
    let mut markdown = String::new();
    let mut slide = 0;
    while zone.before(model_end, 4) {
        let magic = zone.magic().unwrap_or_default();
        if magic == PAGE || magic == MASTER_PAGE {
            let (masters, blocks) = page(&mut zone, encoding)?;
            if magic == PAGE && masters.first().is_some_and(|master| master % 2 == 1) {
                slide += 1;
                write!(markdown, "## Slide {slide}\n\n")?;
                for (kind, text) in &blocks {
                    push_block(&mut markdown, *kind, text);
                }
            }
        } else {
            let (_, _, end) = zone.drawing_header()?;
            zone.seek(end)?;
        }
    }
    Ok(markdown)
}

fn model_info(zone: &mut Zone<'_>, version: u16) -> Result<Encoding, BoxError> {
    if version >= INFO_VERSION {
        zone.skip(JOE)?;
        let end = zone.compat_record()?;
        zone.seek(end)?;
        return Ok(Encoding::default());
    }
    zone.skip(OLD_MODEL_FIELDS)?;
    let encoding = if version >= 1 {
        Encoding::from_id(zone.u16()?)
    } else {
        Encoding::default()
    };
    (0..OLD_MODEL_STRINGS).try_for_each(|_| zone.raw_string().map(|_| ()))?;
    Ok(encoding)
}

type Page = (Vec<u16>, Vec<(Kind, String)>);

fn page(zone: &mut Zone<'_>, encoding: Encoding) -> Result<Page, BoxError> {
    let (_, version, end) = zone.drawing_header()?;
    let mut record = zone.compat_record()?;
    if record != end {
        zone.seek(record)?;
        record = zone.compat_record()?;
    }
    if version >= INFO_VERSION {
        zone.skip(JOE)?;
        let geometry = zone.compat_record()?;
        zone.seek(geometry)?;
    } else {
        zone.skip(OLD_PAGE_FIELDS)?;
    }
    let mut masters = masters(zone, record)?;
    if version == 0 {
        let count = zone.u16()?;
        (0..count).try_for_each(|_| {
            masters.push(zone.u16()?);
            Ok::<(), BoxError>(())
        })?;
    }
    let mut blocks = Vec::new();
    while zone.before(record, 4) && zone.magic() == Some(OBJECT) {
        object(zone, &mut blocks, 0, encoding)?;
    }
    zone.seek(end)?;
    Ok((masters, blocks))
}

fn masters(zone: &mut Zone<'_>, record: usize) -> Result<Vec<u16>, BoxError> {
    let mut masters = Vec::new();
    while zone.before(record, 4)
        && zone
            .magic()
            .is_some_and(|magic| PAGE_PREFIXES.contains(&magic))
    {
        let (magic, _, end) = zone.drawing_header()?;
        if magic == MASTER_LINK {
            masters.push(zone.u16()?);
        } else if magic == MASTER_LINKS {
            (0..zone.u16()?).try_for_each(|_| {
                let (_, _, link_end) = zone.drawing_header()?;
                masters.push(zone.u16()?);
                zone.seek(link_end)
            })?;
        }
        zone.seek(end)?;
    }
    Ok(masters)
}

fn object(
    zone: &mut Zone<'_>,
    blocks: &mut Vec<(Kind, String)>,
    depth: usize,
    encoding: Encoding,
) -> Result<(), BoxError> {
    if depth > MAX_DEPTH {
        return Err("the drawing is nested too deeply".into());
    }
    let (_, version, end) = zone.drawing_header()?;
    if zone.position() == end {
        return Ok(());
    }
    let inventor = zone.bytes(4)?;
    let ident = zone.u16()?;
    let readable = ident == GROUP || TEXT_OBJECTS.contains(&ident);
    if inventor == SDR_INVENTOR && ident != THUMBNAIL && readable {
        let header = zone.compat_record()?;
        zone.seek(header)?;
        if ident == GROUP {
            group(zone, blocks, depth, encoding)?;
        } else {
            text_object(zone, blocks, (version, ident), encoding)?;
        }
    }
    zone.seek(end)
}

fn group(
    zone: &mut Zone<'_>,
    blocks: &mut Vec<(Kind, String)>,
    depth: usize,
    encoding: Encoding,
) -> Result<(), BoxError> {
    let end = zone.compat_record()?;
    zone.raw_string()?;
    zone.skip(9)?;
    while zone.before(end, 4) {
        match zone.magic() {
            Some(OBJECT) => object(zone, blocks, depth + 1, encoding)?,
            Some(END) => return zone.skip(4),
            _ => break,
        }
    }
    Ok(())
}

fn text_object(
    zone: &mut Zone<'_>,
    blocks: &mut Vec<(Kind, String)>,
    (version, ident): (u16, u16),
    encoding: Encoding,
) -> Result<(), BoxError> {
    let attributes = zone.compat_record()?;
    zone.seek(attributes)?;
    zone.compat_record()?;
    zone.skip(1 + TEXT_GEOMETRY)?;
    if zone.u8()? == 0 {
        return Ok(());
    }
    if version >= INFO_VERSION {
        zone.compat_record()?;
    }
    let kind = if ident == OUTLINE {
        Kind::Item
    } else {
        Kind::Paragraph
    };
    blocks.extend(
        outliner(zone, encoding)?
            .into_iter()
            .map(|text| (kind, text)),
    );
    Ok(())
}

fn outliner(zone: &mut Zone<'_>, encoding: Encoding) -> Result<Vec<String>, BoxError> {
    let count = zone.u32()?.min(MAX_PARTS);
    let sync = zone.u32()?;
    let version = OUTLINER_SYNCS
        .iter()
        .position(|&known| known == sync)
        .ok_or("the outliner object is not recognized")?
        + 1;
    if version == OUTLINER_SINGLE {
        return paragraphs(zone, encoding);
    }
    if version == 1 {
        return Err("StarOffice 3 outliner objects are not supported".into());
    }
    (0..count).try_fold(Vec::new(), |mut texts, index| {
        texts.extend(paragraphs(zone, encoding)?);
        zone.u32()?;
        zone.u16()?;
        if index + 1 != count {
            zone.u32()?;
        }
        Ok(texts)
    })
}
