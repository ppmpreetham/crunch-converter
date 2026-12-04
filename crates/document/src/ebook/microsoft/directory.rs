use std::ops::Range;

use crunch_core::BoxError;

const ENCINT_BYTES: usize = 9;
const MAX_ENTRIES: usize = 1 << 20;

struct Entry {
    name: String,
    section: usize,
    span: Range<usize>,
}

#[derive(Default)]
pub struct Directory {
    entries: Vec<Entry>,
}

impl Directory {
    pub fn parse(&mut self, region: &[u8], limit: usize) -> Result<(), BoxError> {
        let mut position = 0;
        for _ in 0..limit {
            if position >= region.len() || self.entries.len() >= MAX_ENTRIES {
                break;
            }
            let length = encint(region, &mut position)?;
            let name = region
                .get(position..position.saturating_add(length))
                .ok_or("the directory entry name is out of bounds")?;
            position += length;
            let section = encint(region, &mut position)?;
            let offset = encint(region, &mut position)?;
            let size = encint(region, &mut position)?;
            self.entries.push(Entry {
                name: String::from_utf8_lossy(name).into_owned(),
                section,
                span: offset
                    ..offset
                        .checked_add(size)
                        .ok_or("the directory entry is too large")?,
            });
        }
        Ok(())
    }

    pub fn find(&self, name: &str) -> Option<(usize, Range<usize>)> {
        self.entries
            .iter()
            .find(|entry| entry.name == name)
            .or_else(|| {
                self.entries
                    .iter()
                    .find(|entry| entry.name.eq_ignore_ascii_case(name))
            })
            .map(|entry| (entry.section, entry.span.clone()))
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.name.as_str())
    }
}

pub fn encint(bytes: &[u8], position: &mut usize) -> Result<usize, BoxError> {
    let mut value: usize = 0;
    for _ in 0..ENCINT_BYTES {
        let byte = *bytes
            .get(*position)
            .ok_or("the directory entry is truncated")?;
        *position += 1;
        value = value
            .checked_mul(128)
            .ok_or("the directory number is too large")?
            | usize::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("the directory number is too long".into())
}
