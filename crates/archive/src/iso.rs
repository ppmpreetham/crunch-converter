use std::char::decode_utf16;
use std::collections::{HashSet, VecDeque};

use crunch_core::BoxError;

use super::bytes::{Bytes, TRUNCATED, slice};
use super::config::MAX_ENTRIES;
use super::entries::Entries;

const SECTOR: usize = 2048;
const FIRST_DESCRIPTOR: usize = 16;
const MAX_DESCRIPTORS: usize = 64;
const IDENTIFIER: &[u8] = b"CD001";
const PRIMARY: u8 = 1;
const SUPPLEMENTARY: u8 = 2;
const TERMINATOR: u8 = 255;
const JOLIET_ESCAPES: [&[u8]; 3] = [b"%/@", b"%/C", b"%/E"];
const ESCAPE_OFFSET: usize = 88;
const BLOCK_SIZE_OFFSET: usize = 128;
const ROOT_OFFSET: usize = 156;
const ROOT_LENGTH: usize = 34;
const NAME_OFFSET: usize = 33;
const DIRECTORY: u8 = 0x02;
const MULTI_EXTENT: u8 = 0x80;
const CURRENT: u8 = 0;
const PARENT: u8 = 1;
const ROCK_RIDGE_NAME: [u8; 2] = *b"NM";
const NAME_IS_SPECIAL: u8 = 0x06;
const SUSP_HEADER: usize = 4;

#[derive(Clone, Copy, PartialEq)]
enum Names {
    Plain,
    Joliet,
}

struct Volume<'a> {
    image: &'a [u8],
    block: usize,
    names: Names,
}

struct Record {
    extent: usize,
    size: usize,
    flags: u8,
    name: Option<String>,
}

pub fn read(input: &[u8]) -> Result<Entries, BoxError> {
    let (primary, joliet) = descriptors(input)?;
    let (descriptor, names) =
        joliet.map_or((primary, Names::Plain), |joliet| (joliet, Names::Joliet));
    let volume = Volume::new(input, descriptor, names)?;
    volume.walk(volume.root(descriptor)?)
}

fn descriptors(input: &[u8]) -> Result<(&[u8], Option<&[u8]>), BoxError> {
    let mut primary = None;
    let mut joliet = None;
    for number in FIRST_DESCRIPTOR..FIRST_DESCRIPTOR + MAX_DESCRIPTORS {
        let descriptor = slice(input, number * SECTOR, SECTOR)?;
        if descriptor.get(1..6) != Some(IDENTIFIER) {
            return Err("not an ISO 9660 image".into());
        }
        match descriptor.first() {
            Some(&PRIMARY) => primary = primary.or(Some(descriptor)),
            Some(&SUPPLEMENTARY) if is_joliet(descriptor) => joliet = joliet.or(Some(descriptor)),
            Some(&TERMINATOR) => break,
            _ => {}
        }
    }
    Ok((
        primary.ok_or("the image has no primary volume descriptor")?,
        joliet,
    ))
}

fn is_joliet(descriptor: &[u8]) -> bool {
    descriptor
        .get(ESCAPE_OFFSET..ESCAPE_OFFSET + 3)
        .is_some_and(|escape| JOLIET_ESCAPES.contains(&escape))
}

impl<'a> Volume<'a> {
    fn new(image: &'a [u8], descriptor: &[u8], names: Names) -> Result<Self, BoxError> {
        let block = usize::from(Bytes::at(descriptor, BLOCK_SIZE_OFFSET).le16()?);
        if block == 0 {
            return Err("the volume has a zero block size".into());
        }
        Ok(Self {
            image,
            block,
            names,
        })
    }

    fn root(&self, descriptor: &[u8]) -> Result<Record, BoxError> {
        self.record(slice(descriptor, ROOT_OFFSET, ROOT_LENGTH)?)
    }

    fn data(&self, record: &Record) -> Result<&'a [u8], BoxError> {
        if record.size == 0 {
            return Ok(&[]);
        }
        let offset = record.extent.checked_mul(self.block).ok_or(TRUNCATED)?;
        slice(self.image, offset, record.size)
    }

    fn record(&self, raw: &[u8]) -> Result<Record, BoxError> {
        let mut bytes = Bytes::at(raw, 2);
        let extent = usize::try_from(bytes.le32()?)?;
        bytes.skip(4)?;
        let size = usize::try_from(bytes.le32()?)?;
        bytes.skip(11)?;
        let flags = bytes.u8()?;
        bytes.skip(6)?;
        let length = usize::from(bytes.u8()?);
        let identifier = bytes.take(length)?;
        let name = match identifier {
            [CURRENT | PARENT] => None,
            _ if self.names == Names::Joliet => Some(strip_version(&joliet_name(identifier))),
            _ => Some(
                rock_ridge_name(system_use(raw))
                    .unwrap_or_else(|| strip_version(&String::from_utf8_lossy(identifier))),
            ),
        };
        Ok(Record {
            extent,
            size,
            flags,
            name,
        })
    }

    fn records(&self, directory: &Record) -> Result<Vec<Record>, BoxError> {
        let data = self.data(directory)?;
        let mut records = Vec::new();
        let mut position = 0;
        while let Some(&length) = data.get(position) {
            if length == 0 {
                position = (position / SECTOR + 1) * SECTOR;
                continue;
            }
            let length = usize::from(length);
            records.push(self.record(slice(data, position, length)?)?);
            position += length;
        }
        Ok(records)
    }

    fn walk(&self, root: Record) -> Result<Entries, BoxError> {
        let mut entries = Entries::default();
        let mut seen = HashSet::from([root.extent]);
        let mut pending = VecDeque::from([(String::new(), root)]);
        while let Some((path, directory)) = pending.pop_front()
            && entries.len() < MAX_ENTRIES
        {
            let mut carry: Option<Vec<u8>> = None;
            for mut record in self.records(&directory)? {
                let Some(name) = record.name.take() else {
                    continue;
                };
                let full = if path.is_empty() {
                    name
                } else {
                    format!("{path}/{name}")
                };
                if record.flags & DIRECTORY != 0 {
                    if seen.len() < MAX_ENTRIES && seen.insert(record.extent) {
                        pending.push_back((full, record));
                    }
                    continue;
                }
                let mut content = carry.take().unwrap_or_default();
                content.extend_from_slice(self.data(&record)?);
                if record.flags & MULTI_EXTENT == 0 {
                    entries.push(full, content);
                } else {
                    carry = Some(content);
                }
            }
        }
        Ok(entries)
    }
}

fn system_use(raw: &[u8]) -> &[u8] {
    let length = usize::from(raw.get(NAME_OFFSET - 1).copied().unwrap_or_default());
    raw.get(NAME_OFFSET + length + (1 - length % 2)..)
        .unwrap_or_default()
}

fn rock_ridge_name(mut area: &[u8]) -> Option<String> {
    let mut name = Vec::new();
    while let [first, second, length, _, ..] = *area {
        let length = usize::from(length);
        let entry = area.get(SUSP_HEADER..length)?;
        if [first, second] == ROCK_RIDGE_NAME
            && let Some((&flags, text)) = entry.split_first()
            && flags & NAME_IS_SPECIAL == 0
        {
            name.extend_from_slice(text);
        }
        area = area.get(length.max(SUSP_HEADER)..)?;
    }
    (!name.is_empty()).then(|| String::from_utf8_lossy(&name).into_owned())
}

fn joliet_name(identifier: &[u8]) -> String {
    decode_utf16(
        identifier
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_be_bytes(pair)),
    )
    .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
    .collect()
}

fn strip_version(name: &str) -> String {
    let stem = name.rsplit_once(';').map_or(name, |(stem, _)| stem);
    stem.strip_suffix('.').unwrap_or(stem).to_owned()
}
