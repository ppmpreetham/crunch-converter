use std::iter;

use crunch_core::BoxError;

use crate::config::{MAX_EBOOK_BYTES, MAX_EBOOK_DEPTH};
use crate::ebook::binary::{be16, be32, slice};

const HUFF_MAGIC: &[u8] = b"HUFF\x00\x00\x00\x18";
const CDIC_MAGIC: &[u8] = b"CDIC\x00\x00\x00\x10";
const CDIC_HEADER: usize = 16;
const PHRASE_LENGTH_MASK: usize = 0x7fff;
const PHRASE_LITERAL: usize = 0x8000;
const INVALID: &str = "the Huff/CDIC data is invalid";

#[derive(Clone, Copy)]
struct Code {
    length: u32,
    terminal: bool,
    maximum: u64,
}

pub struct Huffman {
    codes: Vec<Code>,
    minimums: Vec<u64>,
    maximums: Vec<u64>,
    phrases: Vec<(Vec<u8>, bool)>,
}

impl Huffman {
    pub fn new<'a>(
        huff: &[u8],
        dictionaries: impl IntoIterator<Item = &'a [u8]>,
    ) -> Result<Self, BoxError> {
        if !huff.starts_with(HUFF_MAGIC) {
            return Err(INVALID.into());
        }
        let (first, second) = (be32(huff, 8)?, be32(huff, 12)?);
        let codes = (0..256)
            .map(|index| {
                let value = u64::try_from(be32(huff, first + index * 4)?)?;
                let length = u32::try_from(value & 0x1f)?;
                if length == 0 {
                    return Err(INVALID.into());
                }
                let maximum = (((value >> 8) + 1) << (32 - length)) - 1;
                Ok(Code {
                    length,
                    terminal: value & 0x80 != 0,
                    maximum,
                })
            })
            .collect::<Result<_, BoxError>>()?;
        let limits = (0..64)
            .map(|index| Ok(u64::try_from(be32(huff, second + index * 4)?)?))
            .collect::<Result<Vec<u64>, BoxError>>()?;
        let pairs = limits.as_chunks::<2>().0;
        let minimums = iter::once(0)
            .chain(
                pairs
                    .iter()
                    .zip(1_u32..)
                    .map(|(&[minimum, _], length)| minimum << (32 - length)),
            )
            .collect();
        let maximums = iter::once(0)
            .chain(
                pairs
                    .iter()
                    .zip(1_u32..)
                    .map(|(&[_, maximum], length)| ((maximum + 1) << (32 - length)) - 1),
            )
            .collect();
        let mut huffman = Self {
            codes,
            minimums,
            maximums,
            phrases: Vec::new(),
        };
        dictionaries
            .into_iter()
            .try_for_each(|cdic| huffman.load(cdic))?;
        Ok(huffman)
    }

    fn load(&mut self, cdic: &[u8]) -> Result<(), BoxError> {
        if !cdic.starts_with(CDIC_MAGIC) {
            return Err(INVALID.into());
        }
        let (phrases, bits) = (be32(cdic, 8)?, be32(cdic, 12)?);
        let count = (1_usize << bits.min(16)).min(phrases.saturating_sub(self.phrases.len()));
        (0..count).try_for_each(|index| {
            let offset = be16(cdic, CDIC_HEADER + index * 2)?;
            let header = be16(cdic, CDIC_HEADER + offset)?;
            let phrase = slice(cdic, CDIC_HEADER + offset + 2, header & PHRASE_LENGTH_MASK)?;
            self.phrases
                .push((phrase.to_vec(), header & PHRASE_LITERAL != 0));
            Ok(())
        })
    }

    pub fn unpack(&mut self, data: &[u8]) -> Result<Vec<u8>, BoxError> {
        let mut output = Vec::new();
        self.unpack_into(data, 0, &mut output)?;
        Ok(output)
    }

    fn unpack_into(
        &mut self,
        data: &[u8],
        depth: usize,
        output: &mut Vec<u8>,
    ) -> Result<(), BoxError> {
        if depth > MAX_EBOOK_DEPTH {
            return Err(INVALID.into());
        }
        let mut padded = data.to_vec();
        padded.extend_from_slice(&[0; 8]);
        let mut remaining = i64::try_from(data.len())? * 8;
        let mut position = 0;
        let mut window = word(&padded, 0)?;
        let mut available: i64 = 32;
        loop {
            if available <= 0 {
                position += 4;
                window = word(&padded, position)?;
                available += 32;
            }
            let code = (window >> available) & 0xffff_ffff;
            let (length, maximum) = self.code_for(code)?;
            available -= i64::from(length);
            remaining -= i64::from(length);
            if remaining < 0 {
                return Ok(());
            }
            let index =
                usize::try_from(maximum.checked_sub(code).ok_or(INVALID)? >> (32 - length))?;
            self.expand(index, depth, output)?;
            if output.len() > MAX_EBOOK_BYTES {
                return Err("the Huff/CDIC text is too large".into());
            }
        }
    }

    fn code_for(&self, code: u64) -> Result<(u32, u64), BoxError> {
        let entry = *self
            .codes
            .get(usize::try_from(code >> 24)?)
            .ok_or(INVALID)?;
        if entry.terminal {
            return Ok((entry.length, entry.maximum));
        }
        let mut length = entry.length;
        while code < *self.minimums.get(usize::try_from(length)?).ok_or(INVALID)? {
            length += 1;
        }
        Ok((
            length,
            *self.maximums.get(usize::try_from(length)?).ok_or(INVALID)?,
        ))
    }

    fn expand(&mut self, index: usize, depth: usize, output: &mut Vec<u8>) -> Result<(), BoxError> {
        let (phrase, literal) = self.phrases.get(index).ok_or(INVALID)?;
        if *literal {
            output.extend_from_slice(phrase);
            return Ok(());
        }
        let phrase = phrase.clone();
        let mut expanded = Vec::new();
        self.unpack_into(&phrase, depth + 1, &mut expanded)?;
        output.extend_from_slice(&expanded);
        if let Some(entry) = self.phrases.get_mut(index) {
            *entry = (expanded, true);
        }
        Ok(())
    }
}

fn word(data: &[u8], position: usize) -> Result<u64, BoxError> {
    Ok(u64::from_be_bytes(slice(data, position, 8)?.try_into()?))
}
