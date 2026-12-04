use bzip2::read::BzDecoder;
use crunch_core::BoxError;

use super::bytes::{Bytes, TRUNCATED, copy_back, index, slice};
use super::codec::read_bounded;
use super::config::{MAX_BLOCK, MAX_UNPACKED, UNNAMED_ENTRY};
use super::entries::Entries;

const MAGIC: &[u8] = b"RZIP";
const MAJOR_VERSION: u8 = 2;
const HEADER_SIZE: usize = 24;
const STREAM_HEADER: usize = 13;
const STORED: u8 = 3;
const BZIP2: u8 = 4;
const CONTROL: usize = 0;
const LITERALS: usize = 1;
const CRC_POLYNOMIAL: u32 = 0xEDB8_8320;
const CRC_TABLE: [u32; 256] = crc_table();

struct Head {
    kind: u8,
    packed: usize,
    unpacked: usize,
    next: usize,
}

impl Head {
    fn read(input: &[u8], at: usize) -> Result<Self, BoxError> {
        let mut bytes = Bytes::at(input, at);
        Ok(Self {
            kind: bytes.u8()?,
            packed: usize::try_from(bytes.le32()?)?,
            unpacked: usize::try_from(bytes.le32()?)?,
            next: usize::try_from(bytes.le32()?)?,
        })
    }

    fn is_blank(&self) -> bool {
        self.kind == STORED && self.packed == 0 && self.unpacked == 0
    }
}

#[derive(Default)]
struct Stream {
    buffer: Vec<u8>,
    position: usize,
    next: usize,
}

struct Chunk<'a> {
    input: &'a [u8],
    base: usize,
    consumed: usize,
    streams: [Stream; 2],
}

pub fn read(input: &[u8]) -> Result<Entries, BoxError> {
    let mut header = Bytes::new(input);
    if header.take(MAGIC.len())? != MAGIC || header.u8()? != MAJOR_VERSION {
        return Err("not an rzip 2.x file".into());
    }
    header.skip(1)?;
    let low = header.be32()?;
    let high = header.be32()?;
    let size = index(u64::from(high) << 32 | u64::from(low))?;
    if size > MAX_UNPACKED {
        return Err("the rzip file declares an unsupported size".into());
    }
    let mut output = Vec::new();
    let mut position = HEADER_SIZE;
    while output.len() < size {
        if position >= input.len() {
            return Err(TRUNCATED.into());
        }
        position = Chunk::open(input, position)?.inflate(&mut output, size)?;
    }
    let mut entries = Entries::default();
    entries.push(UNNAMED_ENTRY, output);
    Ok(entries)
}

impl<'a> Chunk<'a> {
    fn open(input: &'a [u8], start: usize) -> Result<Self, BoxError> {
        let mut base = start;
        let mut first = Head::read(input, base)?;
        if first.is_blank() && first.next == 0 {
            base += STREAM_HEADER;
            first = Head::read(input, base)?;
        }
        let second = Head::read(input, base + STREAM_HEADER)?;
        if !first.is_blank() || !second.is_blank() {
            return Err("an rzip chunk starts with a corrupt stream header".into());
        }
        let stream = |next| Stream {
            next,
            ..Stream::default()
        };
        Ok(Self {
            input,
            base,
            consumed: 2 * STREAM_HEADER,
            streams: [stream(first.next), stream(second.next)],
        })
    }

    fn inflate(mut self, output: &mut Vec<u8>, size: usize) -> Result<usize, BoxError> {
        let start = output.len();
        loop {
            let kind = self.number(1)?;
            let length = index(u64::from(self.number(2)?))?;
            if kind == 0 && length == 0 {
                break;
            }
            if length > size - output.len().min(size) {
                return Err("the rzip data overruns its declared size".into());
            }
            if kind == 0 {
                self.read(LITERALS, length, output)?;
            } else {
                let distance = index(u64::from(self.number(4)?))?;
                copy_back(output, distance, length)?;
            }
        }
        let expected = self.number(4)?;
        if crc32(output.get(start..).unwrap_or_default()) != expected {
            return Err("the rzip checksum does not match".into());
        }
        Ok(self.base + self.consumed)
    }

    fn number(&mut self, width: usize) -> Result<u32, BoxError> {
        let mut bytes = Vec::with_capacity(width);
        self.read(CONTROL, width, &mut bytes)?;
        Ok(bytes
            .iter()
            .rev()
            .fold(0, |value, &byte| value << 8 | u32::from(byte)))
    }

    fn read(&mut self, stream: usize, count: usize, sink: &mut Vec<u8>) -> Result<(), BoxError> {
        let mut remaining = count;
        while remaining > 0 {
            let current = self.streams.get_mut(stream).ok_or(TRUNCATED)?;
            let available = current.buffer.get(current.position..).unwrap_or_default();
            if available.is_empty() {
                self.fill(stream)?;
                continue;
            }
            let taken = available
                .get(..remaining.min(available.len()))
                .unwrap_or_default();
            sink.extend_from_slice(taken);
            current.position += taken.len();
            remaining -= taken.len();
        }
        Ok(())
    }

    fn fill(&mut self, stream: usize) -> Result<(), BoxError> {
        let current = self.streams.get_mut(stream).ok_or(TRUNCATED)?;
        if current.next == 0 {
            return Err("an rzip stream ended early".into());
        }
        let at = self.base.checked_add(current.next).ok_or(TRUNCATED)?;
        let head = Head::read(self.input, at)?;
        let packed = slice(self.input, at + STREAM_HEADER, head.packed)?;
        self.consumed = self.consumed.saturating_add(STREAM_HEADER + head.packed);
        if self.consumed > self.input.len() || head.unpacked == 0 || head.unpacked > MAX_BLOCK {
            return Err("an rzip stream block is corrupt".into());
        }
        current.buffer = match head.kind {
            STORED => packed.to_vec(),
            BZIP2 => read_bounded(BzDecoder::new(packed), head.unpacked)?,
            _ => return Err("an rzip stream block uses an unknown compression".into()),
        };
        if current.buffer.len() != head.unpacked {
            return Err("an rzip stream block has the wrong size".into());
        }
        current.position = 0;
        current.next = head.next;
        Ok(())
    }
}

fn crc32(data: &[u8]) -> u32 {
    data.iter().fold(0, |crc, &byte| {
        let [slot, ..] = (crc ^ u32::from(byte)).to_le_bytes();
        CRC_TABLE[usize::from(slot)] ^ (crc >> 8)
    })
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut slot = 0;
    let mut seed: u32 = 0;
    while slot < 256 {
        let mut value = seed;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 == 0 {
                value >> 1
            } else {
                (value >> 1) ^ CRC_POLYNOMIAL
            };
            bit += 1;
        }
        table[slot] = value;
        slot += 1;
        seed += 1;
    }
    table
}
