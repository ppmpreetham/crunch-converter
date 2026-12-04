mod bits;
mod block;
mod checksum;
mod crunch;
mod diff;
mod header;
mod lpc;

use crunch_core::BoxError;
use flate2::{Decompress, FlushDecompress, Status};

use super::config::MAX_SFARK_OUTPUT;
use super::le::u32_at;
use bits::Bits;
use block::Decoder;
use checksum::FileCheck;
use header::Header;

const ZLIB_BLOCK: usize = 256 * 1024;
const LENGTH_FIELD: usize = 4;
const FLAG_NOTES: u32 = 1;
const FLAG_LICENSE: u32 = 2;
const SAMPLE_BYTES: u64 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    PreAudio,
    Audio,
    PostAudio,
    Finished,
}

struct Expansion<'a> {
    header: Header,
    bits: Bits<'a>,
    decoder: Decoder,
    check: FileCheck,
    output: Vec<u8>,
}

pub fn expand(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    let header = Header::find(input)?;
    if usize::try_from(header.original_size)? > MAX_SFARK_OUTPUT {
        return Err("the packed SoundFont is too large".into());
    }
    let mut check = FileCheck::default();
    let rest = [FLAG_LICENSE, FLAG_NOTES]
        .into_iter()
        .filter(|flag| header.flags & flag != 0)
        .try_fold(
            input.get(header.data_start..).unwrap_or_default(),
            |rest, _| skip_text(rest, &mut check),
        )?;
    let mut expansion = Expansion {
        decoder: Decoder::new(header.method),
        header,
        bits: Bits::new(rest),
        check,
        output: Vec::new(),
    };
    let mut section = Section::PreAudio;
    while section != Section::Finished {
        section = match section {
            Section::Audio => expansion.audio()?,
            other => expansion.non_audio(other)?,
        };
    }
    if expansion.check.value() != expansion.header.file_check {
        return Err("the sfArk file checksum fails".into());
    }
    Ok(expansion.output)
}

impl Expansion<'_> {
    fn audio(&mut self) -> Result<Section, BoxError> {
        let written = u64::try_from(self.output.len())?;
        let full = u64::try_from(self.decoder.block_words())? * SAMPLE_BYTES;
        let end = u64::from(self.header.post_audio_start);
        let (bytes, next) = if written + full >= end {
            let remaining = end
                .checked_sub(written)
                .ok_or("the sfArk audio section overlaps its data")?;
            (remaining, Section::PostAudio)
        } else {
            (full, Section::Audio)
        };
        if bytes % SAMPLE_BYTES != 0 {
            return Err("the sfArk audio section has an odd length".into());
        }
        let words = self.decoder.block(
            &mut self.bits,
            usize::try_from(bytes / SAMPLE_BYTES)?,
            &mut self.check,
        )?;
        self.append(
            &words
                .iter()
                .flat_map(|word| word.to_le_bytes())
                .collect::<Vec<_>>(),
        )?;
        Ok(next)
    }

    fn non_audio(&mut self, section: Section) -> Result<Section, BoxError> {
        let length = usize::try_from(self.bits.u32_le()?)?;
        if length > ZLIB_BLOCK {
            return Err("an sfArk data block is too long".into());
        }
        let data = inflate(&self.bits.bytes(length)?)?;
        self.check.bytes(&data);
        self.append(&data)?;
        let written = u64::try_from(self.output.len())?;
        Ok(if written >= u64::from(self.header.original_size) {
            Section::Finished
        } else if section == Section::PreAudio && written >= u64::from(self.header.audio_start) {
            Section::Audio
        } else {
            section
        })
    }

    fn append(&mut self, data: &[u8]) -> Result<(), BoxError> {
        if self.output.len() + data.len() > MAX_SFARK_OUTPUT {
            return Err("the packed SoundFont is too large".into());
        }
        self.output.extend_from_slice(data);
        Ok(())
    }
}

fn skip_text<'a>(rest: &'a [u8], check: &mut FileCheck) -> Result<&'a [u8], BoxError> {
    let length = usize::try_from(u32_at(rest, 0).ok_or("an sfArk text block is truncated")?)?;
    if length == 0 || length > ZLIB_BLOCK {
        return Err("an sfArk text block has an invalid length".into());
    }
    let end = LENGTH_FIELD + length;
    let packed = rest
        .get(LENGTH_FIELD..end)
        .ok_or("an sfArk text block is truncated")?;
    check.bytes(&inflate(packed)?);
    Ok(rest.get(end..).unwrap_or_default())
}

fn inflate(packed: &[u8]) -> Result<Vec<u8>, BoxError> {
    let mut output = Vec::with_capacity(ZLIB_BLOCK);
    match Decompress::new(true).decompress_vec(packed, &mut output, FlushDecompress::Finish)? {
        Status::StreamEnd => Ok(output),
        Status::Ok | Status::BufError => Err("an sfArk zlib block is truncated or too long".into()),
    }
}
