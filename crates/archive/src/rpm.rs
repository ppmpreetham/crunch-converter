use std::str;

use crunch_core::BoxError;

use super::bytes::{Bytes, TRUNCATED, slice};
use super::codec::{Codec, decompress};
use super::entries::Entries;
use super::newc;

const LEAD_MAGIC: &[u8] = &[0xED, 0xAB, 0xEE, 0xDB];
const LEAD_SIZE: usize = 96;
const SIGNATURE_TYPE_OFFSET: usize = 78;
const HEADER_SIGNATURE: u16 = 5;
const HEADER_MAGIC: &[u8] = &[0x8E, 0xAD, 0xE8];
const HEADER_RESERVED: usize = 5;
const INDEX_ENTRY: usize = 16;
const SIGNATURE_ALIGNMENT: usize = 8;
const PAYLOAD_FORMAT: u32 = 1124;
const PAYLOAD_COMPRESSOR: u32 = 1125;
const STRING_TYPE: u32 = 6;
const DEFAULT_COMPRESSOR: &str = "gzip";

struct Header<'a> {
    index: &'a [u8],
    store: &'a [u8],
    end: usize,
}

pub fn read(input: &[u8]) -> Result<Entries, BoxError> {
    let lead = slice(input, 0, LEAD_SIZE)?;
    if !lead.starts_with(LEAD_MAGIC) {
        return Err("not an rpm package".into());
    }
    if Bytes::at(lead, SIGNATURE_TYPE_OFFSET).be16()? != HEADER_SIGNATURE {
        return Err("only rpm packages with a header signature are supported".into());
    }
    let signature = Header::read(input, LEAD_SIZE)?;
    let header = Header::read(input, signature.end.next_multiple_of(SIGNATURE_ALIGNMENT))?;
    if header
        .string(PAYLOAD_FORMAT)
        .is_some_and(|format| format != "cpio")
    {
        return Err("only cpio rpm payloads are supported".into());
    }
    let payload = input.get(header.end..).ok_or(TRUNCATED)?;
    let archive = match compressor(header.string(PAYLOAD_COMPRESSOR))? {
        Some(codec) => decompress(codec, payload)?,
        None => payload.to_vec(),
    };
    newc::read(&archive)
}

fn compressor(name: Option<&str>) -> Result<Option<Codec>, BoxError> {
    Ok(Some(match name.unwrap_or(DEFAULT_COMPRESSOR) {
        "gzip" => Codec::Gzip,
        "bzip2" => Codec::Bzip2,
        "xz" => Codec::Xz,
        "lzma" => Codec::Lzma,
        "zstd" => Codec::Zstd,
        "identity" | "none" => return Ok(None),
        other => return Err(format!("unsupported rpm payload compressor {other}").into()),
    }))
}

impl<'a> Header<'a> {
    fn read(input: &'a [u8], start: usize) -> Result<Self, BoxError> {
        let mut bytes = Bytes::at(input, start);
        if bytes.take(HEADER_MAGIC.len())? != HEADER_MAGIC {
            return Err("an rpm header is corrupt".into());
        }
        bytes.skip(HEADER_RESERVED)?;
        let count = usize::try_from(bytes.be32()?)?;
        let store_size = usize::try_from(bytes.be32()?)?;
        let index = bytes.take(count.checked_mul(INDEX_ENTRY).ok_or(TRUNCATED)?)?;
        let store = bytes.take(store_size)?;
        Ok(Self {
            index,
            store,
            end: bytes.position(),
        })
    }

    fn string(&self, tag: u32) -> Option<&'a str> {
        self.index
            .as_chunks::<INDEX_ENTRY>()
            .0
            .iter()
            .find_map(|entry| {
                let mut fields = Bytes::new(entry);
                if fields.be32().ok()? != tag || fields.be32().ok()? != STRING_TYPE {
                    return None;
                }
                let text = self
                    .store
                    .get(usize::try_from(fields.be32().ok()?).ok()?..)?;
                let end = text.iter().position(|&byte| byte == 0)?;
                str::from_utf8(text.get(..end)?).ok()
            })
    }
}
