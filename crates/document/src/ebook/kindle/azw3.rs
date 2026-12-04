use crunch_core::BoxError;

use super::index::{self, Tags};
use super::text;
use crate::ebook::binary::{be16, be32, slice};
use crate::ebook::codec::windows1252;
use crate::ebook::palm::Database;
use crate::markup::{self, Markup};

const KINDLE: &[u8] = b"BOOKMOBI";
const TOPAZ: &[u8] = b"TPZ";
const KFX: &[u8] = b"\xeaDRMION\xee";
const BOUNDARY: &[u8] = b"BOUNDARY";
const EXTH: &[u8] = b"EXTH";
const FDST: &[u8] = b"FDST";
const ENCRYPTION: usize = 12;
const HEADER_LENGTH: usize = 20;
const CODEPAGE: usize = 28;
const UTF8: usize = 65_001;
const VERSION: usize = 0x68;
const EXTH_FLAGS: usize = 0x80;
const HAS_EXTH: usize = 0x40;
const EXTH_BASE: usize = 16;
const KF8_RECORD: usize = 121;
const FLOW_INDEX: usize = 0xc0;
const FLOW_COUNT: usize = 0xc4;
const FRAGMENT_INDEX: usize = 0xf8;
const SKELETON_INDEX: usize = 0xfc;
const KF8_HEADER_END: usize = 0x108;
const KF8_VERSION: usize = 8;
const NULL_INDEX: usize = 0xffff_ffff;
const FRAGMENT_COUNT: u8 = 1;
const POSITION: u8 = 6;

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    if input.starts_with(TOPAZ) || input.starts_with(KFX) {
        return Err("Topaz and KFX Kindle books are not supported".into());
    }
    let database = Database::open(input)?;
    if !database.kind()?.eq_ignore_ascii_case(KINDLE) {
        return Err("the file is not a Kindle book".into());
    }
    let base = kf8_base(&database)?;
    let header = database.record(base.unwrap_or(0))?;
    if be16(header, ENCRYPTION)? != 0 || be16(database.record(0)?, ENCRYPTION)? != 0 {
        return Err("this Kindle book is DRM protected".into());
    }
    let markup = text::extract(&database, base.unwrap_or(0))?;
    let utf8 = be32(header, CODEPAGE)? == UTF8;
    let parts = match base {
        Some(base) => assemble(
            &database,
            base,
            header,
            flow(&database, base, header, &markup)?,
        )?,
        None => vec![markup],
    };
    parts.iter().try_fold(String::new(), |mut output, part| {
        let html = if utf8 {
            String::from_utf8_lossy(part).into_owned()
        } else {
            windows1252::decode(part)
        };
        output.push_str(&markup::read(&html, Markup::Html)?);
        output.push_str("\n\n");
        Ok(output)
    })
}

fn kf8_base(database: &Database<'_>) -> Result<Option<usize>, BoxError> {
    let header = database.record(0)?;
    if be32(header, VERSION).ok() == Some(KF8_VERSION) && header.len() >= KF8_HEADER_END {
        return Ok(Some(0));
    }
    Ok(exth_kf8_record(header)
        .filter(|&record| record > 0 && database.record(record - 1).ok() == Some(BOUNDARY)))
}

fn exth_kf8_record(header: &[u8]) -> Option<usize> {
    if be32(header, EXTH_FLAGS).ok()? & HAS_EXTH == 0 {
        return None;
    }
    let start = EXTH_BASE.checked_add(be32(header, HEADER_LENGTH).ok()?)?;
    if slice(header, start, 4).ok()? != EXTH {
        return None;
    }
    let mut position = start + 12;
    (0..be32(header, start + 8).ok()?.min(header.len())).find_map(|_| {
        let (kind, size) = (
            be32(header, position).ok()?,
            be32(header, position + 4).ok()?,
        );
        let value = (kind == KF8_RECORD)
            .then(|| be32(header, position + 8).ok())
            .flatten();
        position = position.checked_add(size.max(8))?;
        value.filter(|&record| record != NULL_INDEX)
    })
}

fn flow<'t>(
    database: &Database<'_>,
    base: usize,
    header: &[u8],
    markup: &'t [u8],
) -> Result<&'t [u8], BoxError> {
    let index = be32(header, FLOW_INDEX)?;
    if index == NULL_INDEX || be32(header, FLOW_COUNT)? <= 1 {
        return Ok(markup);
    }
    let table = database.record(base + index)?;
    if !table.starts_with(FDST) {
        return Err("the Kindle book has an invalid flow table".into());
    }
    let start = be32(table, be32(table, 4)?)?;
    let end = be32(table, be32(table, 4)? + 4)?;
    markup
        .get(start..end.min(markup.len()))
        .ok_or_else(|| "the Kindle flow table is out of bounds".into())
}

fn assemble(
    database: &Database<'_>,
    base: usize,
    header: &[u8],
    text: &[u8],
) -> Result<Vec<Vec<u8>>, BoxError> {
    let skeletons = match be32(header, SKELETON_INDEX)? {
        NULL_INDEX => return Ok(vec![text.to_vec()]),
        index => index::read(database, base + index)?,
    };
    let fragments = match be32(header, FRAGMENT_INDEX)? {
        NULL_INDEX => Vec::new(),
        index => index::read(database, base + index)?,
    };
    let mut fragments = fragments.iter();
    skeletons
        .iter()
        .map(|(_, tags)| {
            let (start, length) = position(tags)?;
            let mut skeleton = slice(text, start, length)?.to_vec();
            let mut cursor = start + length;
            for _ in 0..value(tags, FRAGMENT_COUNT, 0)? {
                let (insert, tags) = fragments
                    .next()
                    .ok_or("the Kindle fragment table is too short")?;
                let (_, length) = position(tags)?;
                let offset = insert
                    .parse::<usize>()?
                    .checked_sub(start)
                    .ok_or("the Kindle fragment is out of place")?;
                let part = slice(text, cursor, length)?;
                if offset > skeleton.len() {
                    return Err("the Kindle fragment is out of place".into());
                }
                skeleton.splice(offset..offset, part.iter().copied());
                cursor += length;
            }
            Ok(skeleton)
        })
        .collect()
}

fn position(tags: &Tags) -> Result<(usize, usize), BoxError> {
    Ok((value(tags, POSITION, 0)?, value(tags, POSITION, 1)?))
}

fn value(tags: &Tags, tag: u8, index: usize) -> Result<usize, BoxError> {
    tags.get(&tag)
        .and_then(|values| values.get(index))
        .copied()
        .ok_or_else(|| "the Kindle index entry is incomplete".into())
}
