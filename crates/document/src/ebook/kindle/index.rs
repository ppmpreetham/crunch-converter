use std::collections::HashMap;

use crunch_core::BoxError;

use crate::ebook::binary::{be16, be32, byte, slice, tail};
use crate::ebook::palm::Database;

const INDX: &[u8] = b"INDX";
const TAGX: &[u8] = b"TAGX";
const IDXT: &[u8] = b"IDXT";
const START: usize = 20;
const COUNT: usize = 24;
const TAGX_OFFSET: usize = 180;
const HEADER_END: usize = 184;
const TAG_ENTRY: usize = 4;
const END_OF_CONTROL: u8 = 1;

pub type Tags = HashMap<u8, Vec<usize>>;

#[derive(Clone, Copy)]
struct TagSpec {
    tag: u8,
    values: usize,
    mask: u8,
    end: bool,
}

pub fn read(database: &Database<'_>, record: usize) -> Result<Vec<(String, Tags)>, BoxError> {
    let header = database.record(record)?;
    if !header.starts_with(INDX) {
        return Err("the Kindle index is invalid".into());
    }
    let tagx = match be32(header, TAGX_OFFSET) {
        Ok(offset) if slice(header, offset, 4).ok() == Some(TAGX) => offset,
        _ => find(header, TAGX, HEADER_END).ok_or("the Kindle index has no TAGX section")?,
    };
    let control_bytes = be32(header, tagx + 8)?;
    let specs = (tagx + 12..tagx + be32(header, tagx + 4)?)
        .step_by(TAG_ENTRY)
        .map(|offset| {
            Ok(TagSpec {
                tag: byte(header, offset)?,
                values: usize::from(byte(header, offset + 1)?),
                mask: byte(header, offset + 2)?,
                end: byte(header, offset + 3)? == END_OF_CONTROL,
            })
        })
        .collect::<Result<Vec<_>, BoxError>>()?;
    (record + 1..=record + be32(header, COUNT)?)
        .take_while(|&index| index < database.count())
        .try_fold(Vec::new(), |mut entries, index| {
            entries.extend(entries_of(database.record(index)?, control_bytes, &specs)?);
            Ok(entries)
        })
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|position| position + from)
}

fn entries_of(
    data: &[u8],
    control_bytes: usize,
    specs: &[TagSpec],
) -> Result<Vec<(String, Tags)>, BoxError> {
    let table = be32(data, START)?;
    if slice(data, table, 4)? != IDXT {
        return Err("the Kindle index record is invalid".into());
    }
    let count = be32(data, COUNT)?.min(data.len());
    let mut positions = (0..count)
        .map(|index| be16(data, table + 4 + index * 2))
        .collect::<Result<Vec<_>, _>>()?;
    positions.push(table);
    positions
        .windows(2)
        .map(|pair| {
            let &[start, end] = pair else {
                return Err("the Kindle index entry is out of bounds".into());
            };
            let entry = data
                .get(start..end)
                .ok_or("the Kindle index entry is out of bounds")?;
            let length = usize::from(byte(entry, 0)?);
            let name = String::from_utf8_lossy(slice(entry, 1, length)?).into_owned();
            Ok((name, tags(tail(entry, 1 + length)?, control_bytes, specs)?))
        })
        .collect()
}

fn tags(entry: &[u8], control_bytes: usize, specs: &[TagSpec]) -> Result<Tags, BoxError> {
    let mut data = tail(entry, control_bytes)?;
    let mut control = 0;
    let mut pending = Vec::new();
    specs.iter().try_for_each(|spec| {
        if spec.end {
            control += 1;
            return Ok::<_, BoxError>(());
        }
        let value = byte(entry, control)? & spec.mask;
        if value == 0 {
            return Ok(());
        }
        if value != spec.mask {
            pending.push((
                spec,
                Some(usize::from(value >> spec.mask.trailing_zeros())),
                None,
            ));
        } else if spec.mask.count_ones() > 1 {
            let (size, consumed) = decint(data)?;
            data = tail(data, consumed)?;
            pending.push((spec, None, Some(size)));
        } else {
            pending.push((spec, Some(1), None));
        }
        Ok(())
    })?;
    pending
        .into_iter()
        .try_fold(Tags::new(), |mut tags, (spec, count, size)| {
            let mut values = Vec::new();
            let mut consumed_total = 0;
            while count.map_or(consumed_total < size.unwrap_or(0), |count| {
                values.len() < count * spec.values
            }) {
                let (value, consumed) = decint(data)?;
                data = tail(data, consumed)?;
                consumed_total += consumed;
                values.push(value);
            }
            tags.insert(spec.tag, values);
            Ok(tags)
        })
}

fn decint(data: &[u8]) -> Result<(usize, usize), BoxError> {
    let mut value: usize = 0;
    for (index, &byte) in data.iter().enumerate().take(5) {
        value = (value << 7) | usize::from(byte & 0x7f);
        if byte & 0x80 != 0 {
            return Ok((value, index + 1));
        }
    }
    Err("the Kindle index number is invalid".into())
}
