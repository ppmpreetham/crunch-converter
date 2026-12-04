use crunch_core::BoxError;

use super::binary::{byte, slice, tail};
use super::codec::windows1252;
use crate::config::MAX_EBOOK_BYTES;
use crate::markup::{self, Markup};

const MAGIC: &[u8] = b"!!8-Bit!!";
const DICTIONARY_SIZE: usize = 256;

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let body = input
        .strip_prefix(MAGIC)
        .ok_or("the file has no TCR header")?;
    let (entries, start) = (0..DICTIONARY_SIZE).try_fold(
        (Vec::with_capacity(DICTIONARY_SIZE), 0),
        |(mut entries, position), _| -> Result<_, BoxError> {
            let length = usize::from(byte(body, position)?);
            entries.push(slice(body, position + 1, length)?);
            Ok((entries, position + 1 + length))
        },
    )?;
    let codes = tail(body, start)?;
    let size: usize = codes
        .iter()
        .filter_map(|&code| entries.get(usize::from(code)))
        .map(|entry| entry.len())
        .sum();
    if size > MAX_EBOOK_BYTES {
        return Err("the TCR text is too large".into());
    }
    let text: Vec<u8> = codes
        .iter()
        .filter_map(|&code| entries.get(usize::from(code)))
        .flat_map(|entry| entry.iter().copied())
        .collect();
    markup::read(&windows1252::decode_guess(&text), Markup::Text)
}
