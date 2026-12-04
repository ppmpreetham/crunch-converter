#![cfg(feature = "gpl")]

mod support;

use std::io::Write;
use std::iter::repeat_n;

use crunch_audio::convert;
use crunch_core::{BoxError, Format};
use flate2::Compression;
use flate2::write::ZlibEncoder;
use support::{LEFT, MONO, RIGHT, Sample, decoded, font};

const ADLER_MODULUS: u32 = 65_521;
const RAW_FIX: i16 = 14;
const RICE_FIX: i16 = 4;
const HEADER_LENGTH: usize = 51;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Coding {
    TurboRaw,
    TurboDelta,
    FastBd3Shifted,
    FastBd4,
    StandardBypass,
    MaxBypass,
}

impl Coding {
    fn method(self) -> u8 {
        match self {
            Self::TurboRaw | Self::TurboDelta => 4,
            Self::FastBd3Shifted | Self::FastBd4 => 5,
            Self::StandardBypass => 6,
            Self::MaxBypass => 7,
        }
    }

    fn block_words(self) -> usize {
        match self {
            Self::FastBd3Shifted | Self::FastBd4 => 1024,
            _ => 4096,
        }
    }
}

#[derive(Default)]
struct BitWriter {
    words: Vec<u16>,
    current: u16,
    count: u32,
}

impl BitWriter {
    fn put(&mut self, value: u32, width: u32) {
        for bit in (0..width).rev() {
            self.current = self.current << 1 | u16::from(value >> bit & 1 == 1);
            self.count += 1;
            if self.count == 16 {
                self.words.push(self.current);
                self.current = 0;
                self.count = 0;
            }
        }
    }

    fn flag(&mut self, value: bool) {
        self.put(u32::from(value), 1);
    }

    fn zeros(&mut self, count: u32) {
        (0..count).for_each(|_| self.flag(false));
        self.flag(true);
    }

    fn diff(&mut self, value: i16, previous: i16) {
        let delta = value.wrapping_sub(previous);
        self.zeros(u32::from(delta.unsigned_abs()));
        if delta != 0 {
            self.flag(delta < 0);
        }
    }

    fn bytes(&mut self, data: &[u8]) {
        for byte in data {
            self.put(u32::from(*byte), 8);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.put(0, 16 - self.count);
        }
        self.words
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect()
    }
}

struct Packer {
    coding: Coding,
    bits: BitWriter,
    check: u32,
    fix: i16,
    count: i16,
    bd4_count: i16,
    shift: i16,
    previous: i16,
}

impl Packer {
    fn non_audio(&mut self, data: &[u8]) -> Result<(), BoxError> {
        let packed = zlib(data)?;
        self.bits.bytes(&u32::try_from(packed.len())?.to_le_bytes());
        self.bits.bytes(&packed);
        self.check = adler32(self.check, data);
        Ok(())
    }

    fn audio(&mut self, block: &[i16]) {
        match self.coding {
            Coding::TurboRaw | Coding::TurboDelta => self.turbo(block),
            Coding::FastBd3Shifted => self.fast_bd3(block),
            Coding::FastBd4 => self.fast_bd4(block),
            Coding::StandardBypass | Coding::MaxBypass => self.bypass(block),
        }
    }

    fn turbo(&mut self, block: &[i16]) {
        let delta = self.coding == Coding::TurboDelta;
        let count = i16::from(delta);
        self.bits.diff(count, self.count);
        self.count = count;
        let data = if delta {
            block
                .iter()
                .map(|word| {
                    let difference = word.wrapping_sub(self.previous);
                    self.previous = *word;
                    difference
                })
                .collect()
        } else {
            block.to_vec()
        };
        if delta {
            self.sum(&data);
        }
        self.crunch(&data, 256, !delta);
    }

    fn fast_bd3(&mut self, block: &[i16]) {
        let shifted = block.iter().all(|word| word % 4 == 0);
        self.bits.flag(shifted);
        if shifted {
            if self.shift == 0 {
                self.bits.flag(true);
                let windows = u32::try_from(block.len().div_ceil(64)).unwrap_or_default();
                self.bits.put(0, u32::BITS - (windows - 1).leading_zeros());
                self.bits.diff(2, 0);
                self.shift = 2;
            }
            self.bits.flag(false);
        }
        self.bits.flag(false);
        self.bits.diff(1, self.count);
        self.count = 1;
        self.bits.flag(true);
        let source: Vec<i16> = block
            .iter()
            .map(|word| if shifted { word >> 2 } else { *word })
            .collect();
        let mut encoded = source.clone();
        for index in 0..source.len().saturating_sub(1) {
            let above = source[index + 1];
            encoded[index] = if index == 0 {
                source[0].wrapping_sub(above >> 1)
            } else {
                let below = encoded[index - 1];
                source[index].wrapping_sub((below >> 1) + (above >> 1) + (below & above & 1))
            };
        }
        self.crunch(&encoded, 32, false);
        self.sum(block);
    }

    fn fast_bd4(&mut self, block: &[i16]) {
        self.bits.flag(false);
        self.bits.flag(true);
        self.bits.diff(1, self.bd4_count);
        self.bd4_count = 1;
        let encoded: Vec<i16> = block
            .iter()
            .map(|word| {
                let input = word.wrapping_sub(self.previous);
                self.previous = self.previous.wrapping_add(input / 2);
                input
            })
            .collect();
        self.crunch(&encoded, 32, false);
        self.sum(block);
    }

    fn bypass(&mut self, block: &[i16]) {
        self.bits.flag(false);
        self.bits.flag(false);
        self.bits.diff(0, self.count);
        self.bits.flag(true);
        self.bits.put(0xFFFF, 16);
        self.bits.put(0xFFFF, 16);
        self.crunch(block, 32, false);
        self.sum(block);
    }

    fn crunch(&mut self, data: &[i16], window: usize, raw: bool) {
        for chunk in data.chunks(window) {
            let fix = if chunk.iter().all(|word| *word == 0) {
                -2
            } else if chunk.iter().all(|word| *word == 0 || *word == -1) {
                -1
            } else if raw {
                RAW_FIX
            } else {
                RICE_FIX
            };
            self.bits.diff(fix, self.fix);
            self.fix = fix;
            for word in chunk {
                self.word(*word);
            }
        }
    }

    fn word(&mut self, word: i16) {
        let unsigned = u32::from(word.cast_unsigned());
        match self.fix {
            -2 => {}
            -1 => self.bits.flag(word == -1),
            RAW_FIX => self.bits.put(unsigned, 16),
            _ => {
                let shift = u32::from(RICE_FIX.cast_unsigned());
                let magnitude = u32::from(if word < 0 { !word } else { word }.cast_unsigned());
                let low = (magnitude & ((1 << shift) - 1)) << 1 | u32::from(word < 0);
                self.bits.put(low, shift + 1);
                self.bits.zeros(magnitude >> shift);
            }
        }
    }

    fn sum(&mut self, words: &[i16]) {
        let total = words.iter().fold(0_u32, |sum, word| {
            sum.wrapping_add(u32::from((word ^ (word >> 15)).cast_unsigned()))
        });
        self.check = (self.check << 1).wrapping_add(total);
    }
}

fn adler32(start: u32, data: &[u8]) -> u32 {
    if data.is_empty() {
        return start;
    }
    let (low, high) = data
        .iter()
        .fold((start & 0xFFFF, start >> 16), |(low, high), byte| {
            let low = (low + u32::from(*byte)) % ADLER_MODULUS;
            (low, (high + low) % ADLER_MODULUS)
        });
    high << 16 | low
}

fn zlib(data: &[u8]) -> Result<Vec<u8>, BoxError> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data)?;
    Ok(encoder.finish()?)
}

fn sample_span(sf2: &[u8]) -> Result<(usize, usize), BoxError> {
    let id = sf2
        .windows(4)
        .position(|window| window == b"smpl")
        .ok_or("no smpl chunk")?;
    let size: [u8; 4] = sf2.get(id + 4..id + 8).ok_or("short")?.try_into()?;
    Ok((id + 8, id + 8 + usize::try_from(u32::from_le_bytes(size))?))
}

fn pack(sf2: &[u8], coding: Coding, prefix: &[u8], texts: bool) -> Result<Vec<u8>, BoxError> {
    let (audio_start, audio_end) = sample_span(sf2)?;
    let mut packer = Packer {
        coding,
        bits: BitWriter::default(),
        check: 0,
        fix: 8,
        count: 0,
        bd4_count: 0,
        shift: 0,
        previous: 0,
    };
    let mut text_blocks = Vec::new();
    if texts {
        for text in [b"license text".as_slice(), b"notes text"] {
            let compressed = zlib(text)?;
            text_blocks.extend_from_slice(&u32::try_from(compressed.len())?.to_le_bytes());
            text_blocks.extend_from_slice(&compressed);
            packer.check = adler32(packer.check, text);
        }
    }
    packer.non_audio(sf2.get(..audio_start).ok_or("short")?)?;
    let (words, _) = sf2
        .get(audio_start..audio_end)
        .ok_or("short")?
        .as_chunks::<2>();
    let words: Vec<i16> = words.iter().map(|pair| i16::from_le_bytes(*pair)).collect();
    words
        .chunks(coding.block_words())
        .for_each(|block| packer.audio(block));
    packer.non_audio(sf2.get(audio_end..).ok_or("short")?)?;
    let check = packer.check;
    let stream = packer.bits.finish();
    let header = header(sf2, coding.method(), check, (audio_start, audio_end), texts)?;
    Ok([prefix, &header, &text_blocks, &stream].concat())
}

fn header(
    sf2: &[u8],
    method: u8,
    check: u32,
    (audio_start, audio_end): (usize, usize),
    texts: bool,
) -> Result<Vec<u8>, BoxError> {
    let mut header = Vec::new();
    header.extend_from_slice(&u32::from(texts).wrapping_mul(3).to_le_bytes());
    header.extend_from_slice(&u32::try_from(sf2.len())?.to_le_bytes());
    header.extend_from_slice(&0_u32.to_le_bytes());
    header.extend_from_slice(&check.to_le_bytes());
    header.extend_from_slice(&0_u32.to_le_bytes());
    header.push(20);
    header.extend_from_slice(b"2.15 sfArk");
    header.push(method);
    header.extend_from_slice(&0_u16.to_le_bytes());
    header.extend_from_slice(&u32::try_from(audio_start)?.to_le_bytes());
    header.extend_from_slice(&u32::try_from(audio_end)?.to_le_bytes());
    header.extend_from_slice(b"test.sf2\0");
    let header_check = adler32(0, &header);
    header.splice(16..20, header_check.to_le_bytes());
    Ok(header)
}

fn test_font() -> Vec<u8> {
    let ramp =
        (0..5_000).map(|step| i16::try_from((step * 37) % 4_000 - 2_000).unwrap_or_default() * 4);
    let quiet = (0..300).map(|step| if step % 3 == 0 { -1 } else { 0 });
    let silence = repeat_n(0, 200);
    let loud = (0..700).map(|step| {
        if step % 2 == 0 {
            i16::MAX - 3
        } else {
            i16::MIN
        }
    });
    font(
        &[
            Sample::new(ramp.chain(quiet).chain(silence).collect(), 44_100, MONO, 0),
            Sample::new(loud.collect(), 44_100, MONO, 0),
        ],
        (2, 1),
        false,
    )
}

fn assert_same_audio(sf2: &[u8], sfark: &[u8]) -> Result<(), BoxError> {
    let expected = decoded(&convert(sf2, Format::Sf2, Format::Wav)?)?;
    let actual = decoded(&convert(sfark, Format::Sfark, Format::Wav)?)?;
    assert!(!expected.2.is_empty());
    assert_eq!(actual, expected);
    Ok(())
}

#[test]
fn every_v2_coding_restores_the_original_font() -> Result<(), BoxError> {
    let sf2 = test_font();
    [
        Coding::TurboRaw,
        Coding::TurboDelta,
        Coding::FastBd3Shifted,
        Coding::FastBd4,
        Coding::StandardBypass,
        Coding::MaxBypass,
    ]
    .into_iter()
    .try_for_each(|coding| assert_same_audio(&sf2, &pack(&sf2, coding, &[], false)?))
}

#[test]
fn stereo_fonts_survive_packing() -> Result<(), BoxError> {
    let sf2 = font(
        &[
            Sample::new((0..900).map(|step| step * 4).collect(), 22_050, LEFT, 1),
            Sample::new((0..900).map(|step| -step * 4).collect(), 22_050, RIGHT, 0),
        ],
        (2, 1),
        false,
    );
    let sfark = pack(&sf2, Coding::FastBd3Shifted, &[], false)?;
    assert_same_audio(&sf2, &sfark)?;
    assert_eq!(decoded(&convert(&sfark, Format::Sfark, Format::Wav)?)?.0, 2);
    Ok(())
}

#[test]
fn text_blocks_and_self_extractor_prefixes_are_skipped() -> Result<(), BoxError> {
    let sf2 = test_font();
    let prefix = vec![0x4D; 5_000];
    assert_same_audio(&sf2, &pack(&sf2, Coding::TurboDelta, &prefix, true)?)
}

fn with_header(sfark: &[u8], edit: impl Fn(&mut Vec<u8>)) -> Result<Vec<u8>, BoxError> {
    let mut header = sfark.get(..HEADER_LENGTH).ok_or("short")?.to_vec();
    edit(&mut header);
    header.splice(16..20, 0_u32.to_le_bytes());
    let header_check = adler32(0, &header);
    header.splice(16..20, header_check.to_le_bytes());
    Ok([&header, sfark.get(HEADER_LENGTH..).unwrap_or_default()].concat())
}

#[test]
fn a_wrong_file_checksum_is_rejected() -> Result<(), BoxError> {
    let sf2 = test_font();
    let good = pack(&sf2, Coding::TurboRaw, &[], false)?;
    let wrong = with_header(&good, |header| {
        header.splice(12..16, 1_u32.to_le_bytes());
    })?;
    assert!(convert(&good, Format::Sfark, Format::Wav).is_ok());
    assert!(convert(&wrong, Format::Sfark, Format::Wav).is_err());
    Ok(())
}

#[test]
fn unsupported_and_corrupt_headers_are_rejected() -> Result<(), BoxError> {
    let sf2 = test_font();
    let good = pack(&sf2, Coding::TurboRaw, &[], false)?;
    let version1 = with_header(&good, |header| header[31] = 2)?;
    let custom = with_header(&good, |header| header[31] = 8)?;
    let newer = with_header(&good, |header| header[20] = 31)?;
    let mut corrupt = good.clone();
    corrupt[4] ^= 1;
    let truncated = good.get(..good.len() / 2).ok_or("short")?;
    for input in [
        &version1,
        &custom,
        &newer,
        &corrupt,
        truncated,
        b"not an sfArk file",
    ] {
        assert!(convert(input, Format::Sfark, Format::Wav).is_err());
    }
    let message = convert(&version1, Format::Sfark, Format::Wav)
        .err()
        .map(|error| format!("{error:?}"))
        .unwrap_or_default();
    assert!(message.contains("version 1"));
    Ok(())
}
