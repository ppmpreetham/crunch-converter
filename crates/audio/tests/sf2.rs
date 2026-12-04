mod support;

use crunch_audio::convert;
use crunch_core::{BoxError, Format};
use support::{LEFT, MONO, RIGHT, Sample, decoded, font};

const ROM_MONO: u16 = 0x8001;

fn render(font: &[u8]) -> Result<(u16, u32, Vec<i16>), BoxError> {
    decoded(&convert(font, Format::Sf2, Format::Wav)?)
}

#[test]
fn mono_samples_are_concatenated_in_header_order() -> Result<(), BoxError> {
    let font = font(
        &[
            Sample::new(vec![1, 2, 3], 22_050, MONO, 0),
            Sample::new(vec![-4, -5], 22_050, MONO, 0),
        ],
        (2, 1),
        false,
    );
    assert_eq!(render(&font)?, (1, 22_050, vec![1, 2, 3, -4, -5]));
    Ok(())
}

#[test]
fn linked_pairs_become_stereo_frames() -> Result<(), BoxError> {
    let font = font(
        &[
            Sample::new(vec![10, 20, 30], 44_100, LEFT, 1),
            Sample::new(vec![-10, -20], 44_100, RIGHT, 0),
        ],
        (2, 1),
        false,
    );
    assert_eq!(render(&font)?, (2, 44_100, vec![10, -10, 20, -20, 30, 0]));
    Ok(())
}

#[test]
fn a_font_with_unpaired_samples_stays_mono() -> Result<(), BoxError> {
    let font = font(
        &[
            Sample::new(vec![10, 20], 44_100, LEFT, 1),
            Sample::new(vec![-10, -20], 44_100, RIGHT, 0),
            Sample::new(vec![7], 44_100, MONO, 0),
        ],
        (2, 1),
        false,
    );
    assert_eq!(render(&font)?, (1, 44_100, vec![10, 20, -10, -20, 7]));
    Ok(())
}

#[test]
fn the_most_common_rate_wins_and_others_are_resampled_linearly() -> Result<(), BoxError> {
    let font = font(
        &[
            Sample::new(vec![0, 200, 0], 4_000, MONO, 0),
            Sample::new(vec![1], 8_000, MONO, 0),
            Sample::new(vec![2], 8_000, MONO, 0),
        ],
        (2, 1),
        false,
    );
    assert_eq!(
        render(&font)?,
        (1, 8_000, vec![0, 100, 200, 100, 0, 0, 1, 2])
    );
    Ok(())
}

#[test]
fn sm24_rounds_only_for_version_2_04() -> Result<(), BoxError> {
    let sample = || Sample {
        low: vec![0x80, 0x7F, 0xFF],
        ..Sample::new(vec![1, -1, i16::MAX], 44_100, MONO, 0)
    };
    let rounded = font(&[sample()], (2, 4), true);
    let ignored = font(&[sample()], (2, 1), true);
    assert_eq!(render(&rounded)?.2, vec![2, -1, i16::MAX]);
    assert_eq!(render(&ignored)?.2, vec![1, -1, i16::MAX]);
    Ok(())
}

#[test]
fn rom_samples_and_bad_ranges_are_skipped() -> Result<(), BoxError> {
    let mut font = font(
        &[
            Sample::new(vec![9, 9], 44_100, ROM_MONO, 0),
            Sample::new(vec![5, 6], 44_100, MONO, 0),
        ],
        (2, 1),
        false,
    );
    assert_eq!(render(&font)?.2, vec![5, 6]);
    let shdr = font
        .windows(4)
        .position(|window| window == b"shdr")
        .ok_or("no shdr")?;
    let second_end = shdr + 8 + 46 + 24;
    font.splice(second_end..second_end + 4, 9_999_u32.to_le_bytes());
    assert!(convert(&font, Format::Sf2, Format::Wav).is_err());
    Ok(())
}

#[test]
fn malformed_files_are_rejected() {
    let riff_wave = support::chunk(b"RIFF", b"WAVEdata");
    let no_samples = support::chunk(b"RIFF", b"sfbk");
    let truncated = font(&[Sample::new(vec![1, 2], 44_100, MONO, 0)], (2, 1), false);
    let truncated = truncated.get(..truncated.len() - 10).unwrap_or_default();
    for input in [riff_wave.as_slice(), &no_samples, truncated, b"RIF"] {
        assert!(convert(input, Format::Sf2, Format::Wav).is_err());
    }
}

#[test]
fn fonts_convert_to_lossless_flac() -> Result<(), BoxError> {
    let font = font(
        &[Sample::new(
            (0..2_000).map(|step| step * 7 - 7_000).collect(),
            32_000,
            MONO,
            0,
        )],
        (2, 1),
        false,
    );
    let flac = convert(&font, Format::Sf2, Format::Flac)?;
    let wav = convert(&flac, Format::Flac, Format::Wav)?;
    assert_eq!(decoded(&wav)?, render(&font)?);
    Ok(())
}
