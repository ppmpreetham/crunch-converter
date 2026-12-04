use std::io::Cursor;

use crunch_core::BoxError;
use flacenc::bitsink::ByteSink;
use flacenc::component::BitRepr;
use flacenc::error::Verify;
use flacenc::source::MemSource;
use hound::{SampleFormat, WavSpec, WavWriter};

use super::Pcm;
use super::config::{BITS_PER_SAMPLE, STREAMINFO_MAX_BLOCK, STREAMINFO_MIN_BLOCK};

pub fn wav(pcm: &Pcm) -> Result<Vec<u8>, BoxError> {
    let mut output = Cursor::new(Vec::new());
    let mut writer = WavWriter::new(
        &mut output,
        WavSpec {
            channels: pcm.channels,
            sample_rate: pcm.rate,
            bits_per_sample: BITS_PER_SAMPLE,
            sample_format: SampleFormat::Int,
        },
    )?;
    pcm.samples
        .iter()
        .try_for_each(|sample| writer.write_sample(*sample))?;
    writer.finalize()?;
    Ok(output.into_inner())
}

pub fn flac(pcm: &Pcm) -> Result<Vec<u8>, BoxError> {
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|(_, error)| format!("{error:?}"))?;
    let samples: Vec<i32> = pcm.samples.iter().copied().map(i32::from).collect();
    let source = MemSource::from_samples(
        &samples,
        usize::from(pcm.channels),
        usize::from(BITS_PER_SAMPLE),
        usize::try_from(pcm.rate)?,
    );
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|error| format!("{error:?}"))?;
    let mut sink = ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|error| format!("{error:?}"))?;
    let mut flac = sink.into_inner();
    flac.copy_within(
        STREAMINFO_MAX_BLOCK..STREAMINFO_MAX_BLOCK + 2,
        STREAMINFO_MIN_BLOCK,
    );
    Ok(flac)
}
