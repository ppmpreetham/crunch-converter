use std::io::Read;
use std::str;

use bzip2::read::MultiBzDecoder;
use crunch_core::BoxError;
use flate2::read::ZlibDecoder;
use lzma_rust2::XzReader;

use super::bytes::{Bytes, TRUNCATED, copy_back, index, slice};
use super::config::{MAX_ENTRIES, MAX_UNPACKED};
use super::entries::Entries;

const KOLY: &[u8] = b"koly";
const TRAILER: usize = 512;
const DATA_FORK_OFFSET: usize = 0x18;
const XML_OFFSET: usize = 0xD8;
const MISH: &[u8] = b"mish";
const SECTOR_COUNT_OFFSET: usize = 0x10;
const CHUNK_COUNT_OFFSET: usize = 0xC8;
const MISH_HEADER: usize = 0xCC;
const CHUNK_SIZE: usize = 40;
const SECTOR: usize = 512;
const BLKX_KEY: &str = "<key>blkx</key>";
const ADC_LITERAL: u8 = 0x80;
const ADC_LONG: u8 = 0x40;
const OVERRUN: &str = "a disk image chunk lies outside its partition";

enum Chunk {
    Zero,
    Raw,
    Adc,
    Zlib,
    Bzip2,
    Lzfse,
    Xz,
    Comment,
    End,
}

impl TryFrom<u32> for Chunk {
    type Error = BoxError;

    fn try_from(kind: u32) -> Result<Self, BoxError> {
        Ok(match kind {
            0 | 2 => Self::Zero,
            1 => Self::Raw,
            0x8000_0004 => Self::Adc,
            0x8000_0005 => Self::Zlib,
            0x8000_0006 => Self::Bzip2,
            0x8000_0007 => Self::Lzfse,
            0x8000_0008 => Self::Xz,
            0x7FFF_FFFE => Self::Comment,
            0xFFFF_FFFF => Self::End,
            _ => return Err(format!("unknown disk image chunk type {kind:#x}").into()),
        })
    }
}

struct Partition {
    name: String,
    table: Vec<u8>,
}

pub fn read(input: &[u8]) -> Result<Entries, BoxError> {
    let trailer = trailer(input)?;
    let fork = index(Bytes::at(trailer, DATA_FORK_OFFSET).be64()?)?;
    let mut xml = Bytes::at(trailer, XML_OFFSET);
    let (offset, length) = (index(xml.be64()?)?, index(xml.be64()?)?);
    let plist = str::from_utf8(slice(input, offset, length)?)?;
    let mut entries = Entries::default();
    for (number, partition) in partitions(plist)?.iter().enumerate().take(MAX_ENTRIES) {
        let name = format!("{number}.{}.img", partition.name.replace('/', "_"));
        entries.push(name, unpack(input, fork, &partition.table)?);
    }
    Ok(entries)
}

fn trailer(input: &[u8]) -> Result<&[u8], BoxError> {
    let end = input.len().checked_sub(TRAILER).ok_or(TRUNCATED)?;
    [end, 0]
        .into_iter()
        .filter_map(|offset| slice(input, offset, TRAILER).ok())
        .find(|block| block.starts_with(KOLY))
        .ok_or_else(|| "not an Apple disk image".into())
}

fn partitions(plist: &str) -> Result<Vec<Partition>, BoxError> {
    let (_, after) = plist
        .split_once(BLKX_KEY)
        .ok_or("the disk image has no blkx table")?;
    let array = after
        .split_once("</array>")
        .map_or(after, |(array, _)| array);
    array
        .split("<dict>")
        .skip(1)
        .map(|dict| {
            let name = value(dict, "Name", "string")
                .or_else(|| value(dict, "CFName", "string"))
                .unwrap_or_default();
            let data = value(dict, "Data", "data").ok_or("a blkx entry has no data")?;
            Ok(Partition {
                name: name.trim().to_owned(),
                table: base64(data)?,
            })
        })
        .collect()
}

fn value<'a>(dict: &'a str, key: &str, tag: &str) -> Option<&'a str> {
    let (_, rest) = dict.split_once(&format!("<key>{key}</key>"))?;
    let rest = rest.trim_start().strip_prefix(&format!("<{tag}>"))?;
    rest.split_once(&format!("</{tag}>")).map(|(text, _)| text)
}

fn base64(text: &str) -> Result<Vec<u8>, BoxError> {
    let sextets = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .take_while(|&byte| byte != b'=')
        .map(|byte| match byte {
            b'A'..=b'Z' => Ok(byte - b'A'),
            b'a'..=b'z' => Ok(byte - b'a' + 26),
            b'0'..=b'9' => Ok(byte - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("the blkx data is not valid base64"),
        })
        .collect::<Result<Vec<u8>, _>>()?;
    Ok(sextets
        .chunks(4)
        .flat_map(|group| {
            let bits = group
                .iter()
                .enumerate()
                .fold(0u32, |bits, (slot, &sextet)| {
                    bits | u32::from(sextet) << (18 - 6 * slot)
                });
            let [_, first, second, third] = bits.to_be_bytes();
            [first, second, third]
                .into_iter()
                .take(group.len().saturating_sub(1))
        })
        .collect())
}

fn unpack(input: &[u8], fork: usize, table: &[u8]) -> Result<Vec<u8>, BoxError> {
    if !table.starts_with(MISH) {
        return Err("a blkx entry is not a mish block table".into());
    }
    let mut header = Bytes::at(table, SECTOR_COUNT_OFFSET);
    let size = sectors(header.be64()?)?;
    let base = fork.checked_add(index(header.be64()?)?).ok_or(TRUNCATED)?;
    let count = usize::try_from(Bytes::at(table, CHUNK_COUNT_OFFSET).be32()?)?;
    let mut output = Vec::new();
    for number in 0..count {
        let mut record = Bytes::new(slice(table, MISH_HEADER + number * CHUNK_SIZE, CHUNK_SIZE)?);
        let chunk = Chunk::try_from(record.be32()?)?;
        record.skip(4)?;
        let start = sectors(record.be64()?)?;
        let end = start.saturating_add(sectors(record.be64()?)?);
        let offset = base.checked_add(index(record.be64()?)?).ok_or(TRUNCATED)?;
        let packed = slice(input, offset, index(record.be64()?)?);
        match chunk {
            Chunk::End => break,
            Chunk::Comment => continue,
            _ if start < output.len() || end > size => return Err(OVERRUN.into()),
            _ => {}
        }
        output.resize(start, 0);
        decode(&chunk, packed?, &mut output, end)?;
        output.resize(end, 0);
    }
    output.resize(size, 0);
    Ok(output)
}

fn sectors(count: u64) -> Result<usize, BoxError> {
    index(count)?
        .checked_mul(SECTOR)
        .filter(|&size| size <= MAX_UNPACKED)
        .ok_or_else(|| OVERRUN.into())
}

fn decode(chunk: &Chunk, packed: &[u8], output: &mut Vec<u8>, end: usize) -> Result<(), BoxError> {
    let limit = u64::try_from(end - output.len())?;
    match chunk {
        Chunk::Zero | Chunk::Comment | Chunk::End => {}
        Chunk::Raw => output.extend_from_slice(packed),
        Chunk::Adc => adc(packed, output, end)?,
        Chunk::Zlib => {
            ZlibDecoder::new(packed).take(limit).read_to_end(output)?;
        }
        Chunk::Bzip2 => {
            MultiBzDecoder::new(packed)
                .take(limit)
                .read_to_end(output)?;
        }
        Chunk::Xz => {
            XzReader::new(packed, true)
                .take(limit)
                .read_to_end(output)?;
        }
        Chunk::Lzfse => return Err("LZFSE compressed disk images are not supported".into()),
    }
    Ok(())
}

fn adc(mut packed: &[u8], output: &mut Vec<u8>, end: usize) -> Result<(), BoxError> {
    while let Some((&code, rest)) = packed.split_first()
        && output.len() < end
    {
        packed = if code & ADC_LITERAL != 0 {
            let count = usize::from(code & !ADC_LITERAL) + 1;
            output.extend_from_slice(rest.get(..count).ok_or(TRUNCATED)?);
            rest.get(count..)
        } else if code & ADC_LONG != 0 {
            let [high, low, ..] = *rest else {
                return Err(TRUNCATED.into());
            };
            let distance = usize::from(u16::from_be_bytes([high, low])) + 1;
            copy_back(output, distance, usize::from(code & 0x3F) + 4)?;
            rest.get(2..)
        } else {
            let [low, ..] = *rest else {
                return Err(TRUNCATED.into());
            };
            let distance = usize::from(u16::from_be_bytes([code & 0x03, low])) + 1;
            copy_back(output, distance, usize::from((code & 0x3F) >> 2) + 3)?;
            rest.get(1..)
        }
        .ok_or(TRUNCATED)?;
    }
    Ok(())
}
