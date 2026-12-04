use crunch_core::BoxError;

use super::Pcm;
use super::config::MAX_OUTPUT_SAMPLES;
use super::le::{u16_at, u32_at};
use super::resample::linear;

const RIFF: &[u8] = b"RIFF";
const LIST: &[u8] = b"LIST";
const SFBK: &[u8] = b"sfbk";
const INFO: &[u8] = b"INFO";
const SDTA: &[u8] = b"sdta";
const PDTA: &[u8] = b"pdta";
const IFIL: &[u8] = b"ifil";
const SMPL: &[u8] = b"smpl";
const SM24: &[u8] = b"sm24";
const SHDR: &[u8] = b"shdr";
const CHUNK_HEADER: usize = 8;
const FORM_TYPE: usize = 4;
const SHDR_RECORD: usize = 46;
const SHDR_START: usize = 20;
const SHDR_END: usize = 24;
const SHDR_RATE: usize = 36;
const SHDR_LINK: usize = 42;
const SHDR_TYPE: usize = 44;
const RIGHT_SAMPLE: u16 = 2;
const LEFT_SAMPLE: u16 = 4;
const ROM_SAMPLE: u16 = 0x8000;
const SM24_VERSION: (u16, u16) = (2, 4);
const SM24_ROUNDING: i32 = 0x80;

struct Chunk<'a> {
    id: &'a [u8],
    body: &'a [u8],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Mono,
    Left,
    Right,
}

struct Clip<'a> {
    index: usize,
    data: &'a [i16],
    rate: u32,
    link: usize,
    side: Side,
}

pub fn decode(input: &[u8]) -> Result<Pcm, BoxError> {
    let parts = form(input)?;
    let version = list(&parts, INFO)?
        .and_then(|info| find(&info, IFIL))
        .and_then(|ifil| Some((u16_at(ifil, 0)?, u16_at(ifil, 2)?)))
        .unwrap_or_default();
    let sdta = list(&parts, SDTA)?.ok_or("the font has no sdta list")?;
    let pdta = list(&parts, PDTA)?.ok_or("the font has no pdta list")?;
    let smpl = find(&sdta, SMPL).ok_or("the font has no smpl chunk")?;
    let sm24 = find(&sdta, SM24).filter(|_| version >= SM24_VERSION);
    let words = sample_words(smpl, sm24);
    let shdr = find(&pdta, SHDR).ok_or("the font has no shdr chunk")?;
    render(&clips(shdr, &words))
}

fn form(input: &[u8]) -> Result<Vec<Chunk<'_>>, BoxError> {
    let top = chunks(input)?;
    let riff = top
        .first()
        .filter(|chunk| chunk.id == RIFF && chunk.body.get(..FORM_TYPE) == Some(SFBK))
        .ok_or("the file is not a RIFF sfbk SoundFont")?;
    chunks(riff.body.get(FORM_TYPE..).unwrap_or_default())
}

fn chunks(mut rest: &[u8]) -> Result<Vec<Chunk<'_>>, BoxError> {
    let mut found = Vec::new();
    while rest.len() >= CHUNK_HEADER {
        let size = usize::try_from(u32_at(rest, FORM_TYPE).ok_or("a chunk header is truncated")?)?;
        let end = CHUNK_HEADER
            .checked_add(size)
            .ok_or("a chunk size overflows")?;
        let (Some(id), Some(body)) = (rest.get(..FORM_TYPE), rest.get(CHUNK_HEADER..end)) else {
            return Err("a chunk runs past the end of its parent".into());
        };
        found.push(Chunk { id, body });
        rest = rest.get(end + (size & 1)..).unwrap_or_default();
    }
    Ok(found)
}

fn list<'a>(parts: &[Chunk<'a>], kind: &[u8]) -> Result<Option<Vec<Chunk<'a>>>, BoxError> {
    parts
        .iter()
        .find(|chunk| chunk.id == LIST && chunk.body.get(..FORM_TYPE) == Some(kind))
        .map(|chunk| chunks(chunk.body.get(FORM_TYPE..).unwrap_or_default()))
        .transpose()
}

fn find<'a>(parts: &[Chunk<'a>], id: &[u8]) -> Option<&'a [u8]> {
    parts
        .iter()
        .find(|chunk| chunk.id == id)
        .map(|chunk| chunk.body)
}

fn sample_words(smpl: &[u8], sm24: Option<&[u8]>) -> Vec<i16> {
    let (pairs, _) = smpl.as_chunks::<2>();
    let words = pairs.iter().map(|pair| i16::from_le_bytes(*pair));
    match sm24.filter(|low| low.len() >= smpl.len() / 2) {
        Some(low) => words.zip(low).map(round_24).collect(),
        None => words.collect(),
    }
}

fn round_24((high, low): (i16, &u8)) -> i16 {
    let wide = (i32::from(high) << 8 | i32::from(*low)) + SM24_ROUNDING;
    i16::try_from(wide >> 8).unwrap_or(i16::MAX)
}

fn clips<'a>(shdr: &[u8], words: &'a [i16]) -> Vec<Option<Clip<'a>>> {
    let (records, _) = shdr.as_chunks::<SHDR_RECORD>();
    records
        .iter()
        .take(records.len().saturating_sub(1))
        .enumerate()
        .map(|(index, record)| clip(index, record, words))
        .collect()
}

fn clip<'a>(index: usize, record: &[u8], words: &'a [i16]) -> Option<Clip<'a>> {
    let kind = u16_at(record, SHDR_TYPE)?;
    let start = usize::try_from(u32_at(record, SHDR_START)?).ok()?;
    let end = usize::try_from(u32_at(record, SHDR_END)?).ok()?;
    let rate = u32_at(record, SHDR_RATE).filter(|rate| *rate > 0)?;
    let data = words.get(start..end).filter(|data| !data.is_empty())?;
    let side = match kind & !ROM_SAMPLE {
        LEFT_SAMPLE => Side::Left,
        RIGHT_SAMPLE => Side::Right,
        _ => Side::Mono,
    };
    (kind & ROM_SAMPLE == 0).then_some(Clip {
        index,
        data,
        rate,
        link: usize::from(u16_at(record, SHDR_LINK)?),
        side,
    })
}

fn render(clips: &[Option<Clip<'_>>]) -> Result<Pcm, BoxError> {
    let rate = common_rate(clips).ok_or("the font has no sample data")?;
    match pairs(clips).filter(|pairs| !pairs.is_empty()) {
        Some(pairs) => Ok(Pcm {
            rate,
            channels: 2,
            samples: stereo(&pairs, rate)?,
        }),
        None => Ok(Pcm {
            rate,
            channels: 1,
            samples: mono(clips, rate)?,
        }),
    }
}

fn common_rate(clips: &[Option<Clip<'_>>]) -> Option<u32> {
    let counts = clips
        .iter()
        .flatten()
        .fold(Vec::<(u32, usize)>::new(), |mut counts, clip| {
            match counts.iter_mut().find(|(rate, _)| *rate == clip.rate) {
                Some((_, count)) => *count += 1,
                None => counts.push((clip.rate, 1)),
            }
            counts
        });
    counts
        .into_iter()
        .fold(
            None,
            |best: Option<(u32, usize)>, (rate, count)| match best {
                Some((_, top)) if top >= count => best,
                _ => Some((rate, count)),
            },
        )
        .map(|(rate, _)| rate)
}

fn pairs<'a, 'b>(clips: &'b [Option<Clip<'a>>]) -> Option<Vec<(&'b Clip<'a>, &'b Clip<'a>)>> {
    clips
        .iter()
        .flatten()
        .map(|clip| {
            let partner = clips.get(clip.link)?.as_ref()?;
            let linked = partner.link == clip.index;
            match (clip.side, partner.side) {
                (Side::Left, Side::Right) if linked => Some(Some((clip, partner))),
                (Side::Right, Side::Left) if linked => Some(Some((partner, clip))),
                _ => None,
            }
            .map(|pair| pair.filter(|_| clip.index < partner.index))
        })
        .collect::<Option<Vec<_>>>()
        .map(|pairs| pairs.into_iter().flatten().collect())
}

fn mono(clips: &[Option<Clip<'_>>], rate: u32) -> Result<Vec<i16>, BoxError> {
    clips
        .iter()
        .flatten()
        .try_fold(Vec::new(), |mut out, clip| {
            let room = MAX_OUTPUT_SAMPLES.saturating_sub(out.len());
            out.extend_from_slice(&linear(clip.data, clip.rate, rate, room)?);
            Ok(out)
        })
}

fn stereo(pairs: &[(&Clip<'_>, &Clip<'_>)], rate: u32) -> Result<Vec<i16>, BoxError> {
    pairs.iter().try_fold(Vec::new(), |mut out, (left, right)| {
        let room = MAX_OUTPUT_SAMPLES.saturating_sub(out.len()) / 2;
        let left = linear(left.data, left.rate, rate, room)?;
        let right = linear(right.data, right.rate, rate, room)?;
        (0..left.len().max(right.len())).for_each(|frame| {
            out.push(left.get(frame).copied().unwrap_or(0));
            out.push(right.get(frame).copied().unwrap_or(0));
        });
        Ok(out)
    })
}
