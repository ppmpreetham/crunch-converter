use std::io::Read;

use crunch_core::BoxError;
use flate2::read::ZlibDecoder;

use crate::config::MAX_EBOOK_BYTES;

pub fn inflate(data: &[u8]) -> Result<Vec<u8>, BoxError> {
    let mut output = Vec::new();
    ZlibDecoder::new(data)
        .take(u64::try_from(MAX_EBOOK_BYTES)?)
        .read_to_end(&mut output)?;
    Ok(output)
}
