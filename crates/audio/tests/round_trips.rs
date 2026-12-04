use std::io::Cursor;

use crunch_audio::convert;
use crunch_core::Format;
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

fn tone() -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    let spec = WavSpec {
        channels: 2,
        sample_rate: 8_000,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::new(&mut output, spec).ok();
    for sample in (0..16_000_i16).map(|step| (step % 400 - 200) * 100) {
        writer
            .as_mut()
            .and_then(|writer| writer.write_sample(sample).ok());
    }
    writer.and_then(|writer| writer.finalize().ok());
    output.into_inner()
}

fn samples(wav: &[u8]) -> Vec<i16> {
    WavReader::new(wav)
        .map(|reader| reader.into_samples().flatten().collect())
        .unwrap_or_default()
}

#[test]
fn flac_is_lossless() {
    let wav = tone();
    let restored = convert(&wav, Format::Wav, Format::Flac)
        .and_then(|flac| convert(&flac, Format::Flac, Format::Wav));
    assert!(!samples(&wav).is_empty());
    assert_eq!(restored.map(|wav| samples(&wav)).ok(), Some(samples(&wav)));
}

#[test]
fn flac_is_smaller_than_wav() {
    let wav = tone();
    let flac = convert(&wav, Format::Wav, Format::Flac).map(|flac| flac.len());
    assert!(flac.is_ok_and(|size| size < wav.len()));
}
