use std::ops::RangeInclusive;

use crunch_core::BoxError;
use flate2::Crc;

use super::bytes::{Bytes, copy_back};
use super::config::{MAX_BLOCK, MAX_UNPACKED, UNNAMED_ENTRY};
use super::entries::Entries;

const MAGIC: &[u8] = b"\x89LZO\x00\x0d\x0a\x1a\x0a";
const NEW_HEADER_VERSION: u16 = 0x0940;
const METHODS: RangeInclusive<u8> = 1..=3;
const ADLER32_UNCOMPRESSED: u32 = 0x0001;
const ADLER32_COMPRESSED: u32 = 0x0002;
const EXTRA_FIELD: u32 = 0x0040;
const CRC32_UNCOMPRESSED: u32 = 0x0100;
const CRC32_COMPRESSED: u32 = 0x0200;
const FILTER: u32 = 0x0800;
const CRC32_HEADER: u32 = 0x1000;
const ADLER_MODULUS: u32 = 65_521;
const FIRST_LITERAL_BIAS: u8 = 17;
const LITERAL_STATE: usize = 4;
const M2_MAX_OFFSET: usize = 0x0800;
const M4_BASE: usize = 0x4000;
const END_MARKER_LENGTH: usize = 3;
const OVERRUN: &str = "the lzo data overruns its declared size";

#[derive(Clone, Copy)]
enum Check {
    Adler,
    Crc,
}

impl Check {
    fn of(flags: u32, crc_flag: u32) -> Self {
        if flags & crc_flag == 0 {
            Self::Adler
        } else {
            Self::Crc
        }
    }

    fn digest(self, data: &[u8]) -> u32 {
        match self {
            Self::Adler => adler32(data),
            Self::Crc => {
                let mut crc = Crc::new();
                crc.update(data);
                crc.sum()
            }
        }
    }
}

pub fn read(input: &[u8]) -> Result<Entries, BoxError> {
    let mut bytes = Bytes::new(input);
    let mut name = None;
    let mut output = Vec::new();
    while bytes.rest().starts_with(MAGIC) {
        let (flags, member) = header(&mut bytes)?;
        name.get_or_insert(member);
        blocks(&mut bytes, flags, &mut output)?;
    }
    let name = name.ok_or("not an lzop file")?;
    let mut entries = Entries::default();
    entries.push(
        if name.is_empty() {
            UNNAMED_ENTRY.to_owned()
        } else {
            name
        },
        output,
    );
    Ok(entries)
}

fn header(bytes: &mut Bytes) -> Result<(u32, String), BoxError> {
    bytes.skip(MAGIC.len())?;
    let start = bytes.position();
    let version = bytes.be16()?;
    bytes.skip(2)?;
    let extended = version >= NEW_HEADER_VERSION;
    if extended {
        bytes.skip(2)?;
    }
    if !METHODS.contains(&bytes.u8()?) {
        return Err("unsupported lzop method".into());
    }
    bytes.skip(usize::from(extended))?;
    let flags = bytes.be32()?;
    if flags & FILTER != 0 {
        return Err("lzop filters are not supported".into());
    }
    bytes.skip(if extended { 12 } else { 8 })?;
    let name_length = usize::from(bytes.u8()?);
    let name = String::from_utf8_lossy(bytes.take(name_length)?).into_owned();
    let covered = bytes.since(start);
    if bytes.be32()? != Check::of(flags, CRC32_HEADER).digest(covered) {
        return Err("the lzop header checksum does not match".into());
    }
    if flags & EXTRA_FIELD != 0 {
        let length = usize::try_from(bytes.be32()?)?;
        bytes.skip(length)?;
        bytes.skip(4)?;
    }
    Ok((flags, name))
}

fn blocks(bytes: &mut Bytes, flags: u32, output: &mut Vec<u8>) -> Result<(), BoxError> {
    loop {
        let unpacked = usize::try_from(bytes.be32()?)?;
        if unpacked == 0 {
            return Ok(());
        }
        let packed = usize::try_from(bytes.be32()?)?;
        if unpacked > MAX_BLOCK || packed > unpacked {
            return Err("an lzop block has impossible sizes".into());
        }
        let expected = (flags & (ADLER32_UNCOMPRESSED | CRC32_UNCOMPRESSED) != 0)
            .then(|| bytes.be32())
            .transpose()?;
        if flags & (ADLER32_COMPRESSED | CRC32_COMPRESSED) != 0 && packed < unpacked {
            bytes.skip(4)?;
        }
        let data = bytes.take(packed)?;
        if output.len().saturating_add(unpacked) > MAX_UNPACKED {
            return Err(OVERRUN.into());
        }
        let start = output.len();
        if packed == unpacked {
            output.extend_from_slice(data);
        } else {
            Lzo1x::new(data, output, unpacked).run()?;
        }
        let block = output.get(start..).unwrap_or_default();
        if expected.is_some_and(|sum| sum != Check::of(flags, CRC32_UNCOMPRESSED).digest(block)) {
            return Err("an lzop block checksum does not match".into());
        }
    }
}

fn adler32(data: &[u8]) -> u32 {
    let (low, high) = data.iter().fold((1, 0), |(low, high), &byte| {
        let low = (low + u32::from(byte)) % ADLER_MODULUS;
        (low, (high + low) % ADLER_MODULUS)
    });
    high << 16 | low
}

struct Lzo1x<'a, 'b> {
    input: Bytes<'a>,
    output: &'b mut Vec<u8>,
    start: usize,
    end: usize,
}

impl<'a, 'b> Lzo1x<'a, 'b> {
    fn new(data: &'a [u8], output: &'b mut Vec<u8>, size: usize) -> Self {
        let start = output.len();
        Self {
            input: Bytes::new(data),
            end: start + size,
            output,
            start,
        }
    }

    fn run(mut self) -> Result<(), BoxError> {
        let mut state = self.start()?;
        while let Some(next) = self.step(state)? {
            state = next;
        }
        if self.output.len() == self.end {
            Ok(())
        } else {
            Err("an lzo block is shorter than its declared size".into())
        }
    }

    fn start(&mut self) -> Result<usize, BoxError> {
        let Some(&first) = self.input.rest().first() else {
            return Err("an lzo block is empty".into());
        };
        if first <= FIRST_LITERAL_BIAS {
            return Ok(0);
        }
        self.input.skip(1)?;
        let run = usize::from(first - FIRST_LITERAL_BIAS);
        self.literals(run)?;
        Ok(run.min(LITERAL_STATE))
    }

    fn step(&mut self, state: usize) -> Result<Option<usize>, BoxError> {
        let code = usize::from(self.input.u8()?);
        let (distance, length, next) = match code {
            0..=15 if state == 0 => {
                let run = if code == 0 { self.extended(15)? } else { code };
                self.literals(run.saturating_add(3))?;
                return Ok(Some(LITERAL_STATE));
            }
            0..=15 => {
                let high = usize::from(self.input.u8()?) << 2;
                if state == LITERAL_STATE {
                    (M2_MAX_OFFSET + 1 + (code >> 2) + high, 3, code & 3)
                } else {
                    (1 + (code >> 2) + high, 2, code & 3)
                }
            }
            16..=31 => {
                let length = self.length(code & 7, 7)?;
                let word = usize::from(self.input.le16()?);
                let distance = ((code & 8) << 11) + (word >> 2);
                if distance == 0 {
                    return finish(length);
                }
                (distance + M4_BASE, length, word & 3)
            }
            32..=63 => {
                let length = self.length(code & 31, 31)?;
                let word = usize::from(self.input.le16()?);
                (1 + (word >> 2), length, word & 3)
            }
            _ => {
                let high = usize::from(self.input.u8()?) << 3;
                (1 + ((code >> 2) & 7) + high, (code >> 5) + 1, code & 3)
            }
        };
        self.reserve(length)?;
        if distance > self.output.len() - self.start {
            return Err("an lzo match points before the block".into());
        }
        copy_back(self.output, distance, length)?;
        self.literals(next)?;
        Ok(Some(next))
    }

    fn length(&mut self, bits: usize, mask: usize) -> Result<usize, BoxError> {
        let base = if bits == 0 {
            self.extended(mask)?
        } else {
            bits
        };
        Ok(base.saturating_add(2))
    }

    fn extended(&mut self, base: usize) -> Result<usize, BoxError> {
        let mut zeros: usize = 0;
        loop {
            match self.input.u8()? {
                0 => zeros += 1,
                byte => {
                    return zeros
                        .checked_mul(255)
                        .and_then(|sum| sum.checked_add(base + usize::from(byte)))
                        .ok_or_else(|| OVERRUN.into());
                }
            }
        }
    }

    fn reserve(&self, count: usize) -> Result<(), BoxError> {
        if count > self.end - self.output.len() {
            return Err(OVERRUN.into());
        }
        Ok(())
    }

    fn literals(&mut self, count: usize) -> Result<(), BoxError> {
        self.reserve(count)?;
        self.output.extend_from_slice(self.input.take(count)?);
        Ok(())
    }
}

fn finish(length: usize) -> Result<Option<usize>, BoxError> {
    if length == END_MARKER_LENGTH {
        Ok(None)
    } else {
        Err("the lzo end marker is malformed".into())
    }
}
