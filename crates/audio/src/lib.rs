mod config;
mod decode;
mod encode;
mod le;
mod resample;
mod sf2;
#[cfg(feature = "gpl")]
mod sfark;

use crunch_core::{BoxError, ConvertError, Format};

struct Pcm {
    rate: u32,
    channels: u16,
    samples: Vec<i16>,
}

#[must_use]
pub fn reads(format: Format) -> bool {
    matches!(
        format,
        Format::Mp3
            | Format::Aac
            | Format::M4a
            | Format::M4b
            | Format::Flac
            | Format::Oga
            | Format::Wav
            | Format::Aiff
            | Format::Caf
            | Format::Sf2
    ) || (cfg!(feature = "gpl") && format == Format::Sfark)
}

#[must_use]
pub fn writes(format: Format) -> bool {
    matches!(format, Format::Wav | Format::Flac)
}

pub fn convert(input: &[u8], from: Format, to: Format) -> Result<Vec<u8>, ConvertError> {
    if !reads(from) || !writes(to) {
        return Err(ConvertError::Unsupported { from, to });
    }
    let pcm = read(input, from).map_err(ConvertError::read(from))?;
    match to {
        Format::Flac => encode::flac(&pcm),
        _ => encode::wav(&pcm),
    }
    .map_err(ConvertError::write(to))
}

fn read(input: &[u8], from: Format) -> Result<Pcm, BoxError> {
    match from {
        Format::Sf2 => sf2::decode(input),
        #[cfg(feature = "gpl")]
        Format::Sfark => sf2::decode(&sfark::expand(input)?),
        _ => decode::decode(input, from),
    }
}
