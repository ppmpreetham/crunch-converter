use crunch_core::BoxError;
use flate2::Crc;
use flate2::read::DeflateDecoder;

use super::bytes::{Bytes, index};
use super::codec::read_bounded;
use super::config::{MAX_ENTRIES, MAX_UNPACKED};
use super::entries::Entries;

const ARCHIVE: [u8; 4] = *b"ALZ\x01";
const LOCAL: [u8; 4] = *b"BLZ\x01";
const CENTRAL: [u8; 4] = *b"CLZ\x01";
const END: [u8; 4] = *b"CLZ\x02";
const ARCHIVE_REST: usize = 4;
const CENTRAL_REST: usize = 12;
const TIME_SIZE: usize = 4;
const DIRECTORY: u8 = 0x10;
const ENCRYPTED: u8 = 0x01;
const STORED: u8 = 0;
const BZIP2: u8 = 1;
const DEFLATE: u8 = 2;

#[derive(Default)]
struct Sizes {
    method: u8,
    crc: u32,
    packed: usize,
    unpacked: usize,
}

pub fn read(input: &[u8]) -> Result<Entries, BoxError> {
    let mut bytes = Bytes::new(input);
    if bytes.array()? != ARCHIVE {
        return Err("not an ALZip archive".into());
    }
    bytes.skip(ARCHIVE_REST)?;
    let mut entries = Entries::default();
    while !bytes.is_empty() && entries.len() < MAX_ENTRIES {
        match bytes.array()? {
            LOCAL => {
                if let Some((name, content)) = entry(&mut bytes)? {
                    entries.push(name, content);
                }
            }
            ARCHIVE => bytes.skip(ARCHIVE_REST)?,
            CENTRAL => bytes.skip(CENTRAL_REST)?,
            END => break,
            _ => return Err("the ALZip archive has a corrupt record".into()),
        }
    }
    Ok(entries)
}

fn entry(bytes: &mut Bytes) -> Result<Option<(String, Vec<u8>)>, BoxError> {
    let name_length = usize::from(bytes.le16()?);
    let attributes = bytes.u8()?;
    bytes.skip(TIME_SIZE)?;
    let descriptor = bytes.u8()?;
    bytes.skip(1)?;
    let sizes = sizes(bytes, usize::from(descriptor >> 4))?;
    let name = String::from_utf8_lossy(bytes.take(name_length)?).replace('\\', "/");
    if descriptor & ENCRYPTED != 0 {
        return Err("encrypted ALZip archives are not supported".into());
    }
    let packed = bytes.take(sizes.packed)?;
    if attributes & DIRECTORY != 0 {
        return Ok(None);
    }
    let content = match sizes.method {
        STORED => packed.to_vec(),
        DEFLATE => read_bounded(DeflateDecoder::new(packed), sizes.unpacked)?,
        BZIP2 => return Err("ALZip's modified bzip2 method is not supported".into()),
        _ => return Err("the ALZip entry uses an unknown method".into()),
    };
    let mut crc = Crc::new();
    crc.update(&content);
    if content.len() != sizes.unpacked || crc.sum() != sizes.crc {
        return Err(format!("{name} is corrupt in the ALZip archive").into());
    }
    Ok(Some((name, content)))
}

fn sizes(bytes: &mut Bytes, width: usize) -> Result<Sizes, BoxError> {
    if width == 0 {
        return Ok(Sizes::default());
    }
    let method = bytes.u8()?;
    bytes.skip(1)?;
    let crc = bytes.le32()?;
    let packed = index(bytes.le_sized(width)?)?;
    let unpacked = index(bytes.le_sized(width)?)?;
    if unpacked > MAX_UNPACKED {
        return Err("an ALZip entry is too large".into());
    }
    Ok(Sizes {
        method,
        crc,
        packed,
        unpacked,
    })
}
