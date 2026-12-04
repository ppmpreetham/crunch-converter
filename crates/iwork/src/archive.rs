use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::ops::Range;

use crunch_core::BoxError;
use zip::ZipArchive;

use crate::config::{MAX_ENTRIES, MAX_OUTPUT};
use crate::protobuf::{Message, varint};
use crate::snappy::decompress;

const SNAPPY_CHUNK: u8 = 0;
const CHUNK_HEADER: usize = 4;
const ARCHIVE_SUFFIX: &str = ".iwa";
const NESTED_INDEX: &str = "Index.zip";
const ARCHIVE_IDENTIFIER: u32 = 1;
const ARCHIVE_MESSAGES: u32 = 2;
const MESSAGE_TYPE: u32 = 1;
const MESSAGE_LENGTH: u32 = 3;

struct Entry {
    kind: u32,
    buffer: usize,
    range: Range<usize>,
}

pub struct Archive {
    buffers: Vec<Vec<u8>>,
    objects: BTreeMap<u64, Entry>,
}

impl Archive {
    pub fn open(input: &[u8]) -> Result<Self, BoxError> {
        let mut zip = ZipArchive::new(Cursor::new(input))?;
        if let Some(index) = zip.index_for_name(NESTED_INDEX) {
            let nested = read_entry(&mut zip, index)?;
            return Self::open(&nested);
        }
        let mut archive = Self {
            buffers: Vec::new(),
            objects: BTreeMap::new(),
        };
        (0..zip.len().min(MAX_ENTRIES)).try_for_each(|index| {
            let is_archive = zip
                .name_for_index(index)
                .is_some_and(|name| name.ends_with(ARCHIVE_SUFFIX));
            if is_archive {
                archive.add(unframe(&read_entry(&mut zip, index)?)?)?;
            }
            Ok::<(), BoxError>(())
        })?;
        if archive.objects.is_empty() {
            return Err("the package has no iWork archives".into());
        }
        Ok(archive)
    }

    fn add(&mut self, stream: Vec<u8>) -> Result<(), BoxError> {
        let buffer = self.buffers.len();
        let mut position = 0;
        while position < stream.len() {
            let (length, start) =
                varint(&stream, position).ok_or("an archive header is truncated")?;
            let end = start + usize::try_from(length)?;
            let info = Message::new(
                stream
                    .get(start..end)
                    .ok_or("an archive header is truncated")?,
            );
            position = end;
            let identifier = info.varint(ARCHIVE_IDENTIFIER).unwrap_or_default();
            info.messages(ARCHIVE_MESSAGES)
                .enumerate()
                .try_for_each(|(index, message)| {
                    let length =
                        usize::try_from(message.varint(MESSAGE_LENGTH).unwrap_or_default())?;
                    let range = position..position + length;
                    if range.end > stream.len() {
                        return Err::<(), BoxError>("an archive payload is truncated".into());
                    }
                    position = range.end;
                    if index == 0 {
                        let kind = u32::try_from(message.varint(MESSAGE_TYPE).unwrap_or_default())?;
                        self.objects.insert(
                            identifier,
                            Entry {
                                kind,
                                buffer,
                                range,
                            },
                        );
                    }
                    Ok(())
                })?;
        }
        self.buffers.push(stream);
        Ok(())
    }

    #[must_use]
    pub fn kind(&self, identifier: u64) -> Option<u32> {
        self.objects.get(&identifier).map(|entry| entry.kind)
    }

    #[must_use]
    pub fn message(&self, identifier: u64) -> Option<Message<'_>> {
        let entry = self.objects.get(&identifier)?;
        Some(Message::new(
            self.buffers.get(entry.buffer)?.get(entry.range.clone())?,
        ))
    }

    pub fn of_kind(&self, kind: u32) -> impl Iterator<Item = u64> {
        self.objects
            .iter()
            .filter(move |(_, entry)| entry.kind == kind)
            .map(|(&identifier, _)| identifier)
    }
}

fn read_entry(zip: &mut ZipArchive<Cursor<&[u8]>>, index: usize) -> Result<Vec<u8>, BoxError> {
    let mut data = Vec::new();
    zip.by_index(index)?
        .take(u64::try_from(MAX_OUTPUT)?)
        .read_to_end(&mut data)?;
    Ok(data)
}

fn unframe(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    let mut output = Vec::new();
    let mut position = 0;
    while let Some(&[kind, low, middle, high]) = input.get(position..position + CHUNK_HEADER) {
        if kind != SNAPPY_CHUNK {
            return Err("the archive chunk is not snappy compressed".into());
        }
        let length = usize::from(low) | usize::from(middle) << 8 | usize::from(high) << 16;
        let start = position + CHUNK_HEADER;
        let chunk = input
            .get(start..start + length)
            .ok_or("an archive chunk is truncated")?;
        output.extend(decompress(chunk)?);
        if output.len() > MAX_OUTPUT {
            return Err("the archive is too large".into());
        }
        position = start + length;
    }
    Ok(output)
}
