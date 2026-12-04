use std::io::{Read, Write};

use bzip2::read::MultiBzDecoder;
use bzip2::write::BzEncoder;
use crunch_core::BoxError;
use flate2::read::MultiGzDecoder;
use flate2::write::GzEncoder;
use lzma_rust2::{
    LzipOptions, LzipReader, LzipWriter, LzmaOptions, LzmaReader, LzmaWriter, XzOptions, XzReader,
    XzWriter,
};
use ruzstd::decoding::StreamingDecoder;
use ruzstd::encoding::{CompressionLevel, compress_to_vec};

use super::config::{LZMA_PRESET, MAX_UNPACKED};

#[derive(Clone, Copy)]
pub enum Codec {
    Gzip,
    Bzip2,
    Xz,
    Lzma,
    Lzip,
    Zstd,
}

pub fn compress(codec: Codec, data: &[u8]) -> Result<Vec<u8>, BoxError> {
    match codec {
        Codec::Gzip => finish_with(
            GzEncoder::new(Vec::new(), flate2::Compression::default()),
            data,
            GzEncoder::finish,
        ),
        Codec::Bzip2 => finish_with(
            BzEncoder::new(Vec::new(), bzip2::Compression::default()),
            data,
            BzEncoder::finish,
        ),
        Codec::Xz => finish_with(
            XzWriter::new(Vec::new(), XzOptions::with_preset(LZMA_PRESET))?,
            data,
            XzWriter::finish,
        ),
        Codec::Lzma => finish_with(
            LzmaWriter::new_use_header(
                Vec::new(),
                &LzmaOptions::with_preset(LZMA_PRESET),
                Some(u64::try_from(data.len())?),
            )?,
            data,
            LzmaWriter::finish,
        ),
        Codec::Lzip => finish_with(
            LzipWriter::new(Vec::new(), LzipOptions::with_preset(LZMA_PRESET)),
            data,
            LzipWriter::finish,
        ),
        Codec::Zstd => Ok(compress_to_vec(data, CompressionLevel::Fastest)),
    }
}

pub fn decompress(codec: Codec, data: &[u8]) -> Result<Vec<u8>, BoxError> {
    match codec {
        Codec::Gzip => read_bounded(MultiGzDecoder::new(data), MAX_UNPACKED),
        Codec::Bzip2 => read_bounded(MultiBzDecoder::new(data), MAX_UNPACKED),
        Codec::Xz => read_bounded(XzReader::new(data, true), MAX_UNPACKED),
        Codec::Lzma => read_bounded(
            LzmaReader::new_mem_limit(data, u32::MAX, None)?,
            MAX_UNPACKED,
        ),
        Codec::Lzip => read_bounded(LzipReader::new(data), MAX_UNPACKED),
        Codec::Zstd => read_bounded(StreamingDecoder::new(data)?, MAX_UNPACKED),
    }
}

pub fn read_bounded(reader: impl Read, limit: usize) -> Result<Vec<u8>, BoxError> {
    let mut output = Vec::new();
    reader
        .take(u64::try_from(limit)?.saturating_add(1))
        .read_to_end(&mut output)?;
    if output.len() > limit {
        return Err("the unpacked data is larger than its declared size".into());
    }
    Ok(output)
}

fn finish_with<W: Write, E: Into<BoxError>>(
    mut writer: W,
    data: &[u8],
    finish: impl FnOnce(W) -> Result<Vec<u8>, E>,
) -> Result<Vec<u8>, BoxError> {
    writer.write_all(data)?;
    finish(writer).map_err(Into::into)
}
