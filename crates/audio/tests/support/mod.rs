use crunch_core::BoxError;
use hound::WavReader;

pub const MONO: u16 = 1;
pub const RIGHT: u16 = 2;
pub const LEFT: u16 = 4;
const SAMPLE_GAP: usize = 46;

pub struct Sample {
    pub data: Vec<i16>,
    pub low: Vec<u8>,
    pub rate: u32,
    pub link: u16,
    pub kind: u16,
}

impl Sample {
    pub fn new(data: Vec<i16>, rate: u32, kind: u16, link: u16) -> Self {
        Self {
            data,
            low: Vec::new(),
            rate,
            link,
            kind,
        }
    }
}

pub fn chunk(id: &[u8], body: &[u8]) -> Vec<u8> {
    let size = u32::try_from(body.len()).unwrap_or(u32::MAX);
    let mut out = [id, &size.to_le_bytes(), body].concat();
    if body.len() % 2 == 1 {
        out.push(0);
    }
    out
}

pub fn list(kind: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    chunk(b"LIST", &[kind, &children.concat()].concat())
}

pub fn font(samples: &[Sample], version: (u16, u16), with_sm24: bool) -> Vec<u8> {
    let mut smpl = Vec::new();
    let mut sm24 = Vec::new();
    let mut shdr = Vec::new();
    for sample in samples {
        let start = u32::try_from(smpl.len() / 2).unwrap_or_default();
        sample
            .data
            .iter()
            .for_each(|word| smpl.extend_from_slice(&word.to_le_bytes()));
        sm24.extend(
            (0..sample.data.len()).map(|index| sample.low.get(index).copied().unwrap_or(0)),
        );
        let end = u32::try_from(smpl.len() / 2).unwrap_or_default();
        smpl.resize(smpl.len() + SAMPLE_GAP * 2, 0);
        sm24.resize(sm24.len() + SAMPLE_GAP, 0);
        shdr.extend_from_slice(&header(b"sample", start, end, sample));
    }
    shdr.extend_from_slice(&header(b"EOS", 0, 0, &Sample::new(Vec::new(), 0, 0, 0)));
    let mut sdta = vec![chunk(b"smpl", &smpl)];
    if with_sm24 {
        sdta.push(chunk(b"sm24", &sm24));
    }
    let ifil = [version.0.to_le_bytes(), version.1.to_le_bytes()].concat();
    let info = list(
        b"INFO",
        &[chunk(b"ifil", &ifil), chunk(b"INAM", b"Test\0\0")],
    );
    let pdta = list(b"pdta", &[chunk(b"shdr", &shdr)]);
    chunk(
        b"RIFF",
        &[b"sfbk".as_slice(), &info, &list(b"sdta", &sdta), &pdta].concat(),
    )
}

fn header(name: &[u8], start: u32, end: u32, sample: &Sample) -> Vec<u8> {
    let mut record = name.to_vec();
    record.resize(20, 0);
    for value in [start, end, start, end, sample.rate] {
        record.extend_from_slice(&value.to_le_bytes());
    }
    record.extend_from_slice(&[60, 0]);
    record.extend_from_slice(&sample.link.to_le_bytes());
    record.extend_from_slice(&sample.kind.to_le_bytes());
    record
}

pub fn decoded(wav: &[u8]) -> Result<(u16, u32, Vec<i16>), BoxError> {
    let reader = WavReader::new(wav)?;
    let spec = reader.spec();
    let samples = reader.into_samples().collect::<Result<Vec<i16>, _>>()?;
    Ok((spec.channels, spec.sample_rate, samples))
}
