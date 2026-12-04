mod config;
mod eot;
mod woff;

use crunch_core::{BoxError, ConvertError, Format};
use ttf2woff2::BrotliQuality;

use config::WOFF2_QUALITY;

#[must_use]
pub fn reads(format: Format) -> bool {
    matches!(
        format,
        Format::Ttf | Format::Otf | Format::Woff | Format::Woff2 | Format::Eot
    )
}

#[must_use]
pub fn writes(format: Format) -> bool {
    reads(format)
}

pub fn convert(input: &[u8], from: Format, to: Format) -> Result<Vec<u8>, ConvertError> {
    if !reads(from) || !writes(to) {
        return Err(ConvertError::Unsupported { from, to });
    }
    let sfnt = read(input, from).map_err(ConvertError::read(from))?;
    write(sfnt, to).map_err(ConvertError::write(to))
}

fn read(input: &[u8], from: Format) -> Result<Vec<u8>, BoxError> {
    match from {
        Format::Woff => Ok(wuff::decompress_woff1(input).map_err(|error| format!("{error:?}"))?),
        Format::Woff2 => Ok(wuff::decompress_woff2(input).map_err(|error| format!("{error:?}"))?),
        Format::Eot => eot::read(input),
        _ => Ok(input.to_vec()),
    }
}

fn write(sfnt: Vec<u8>, to: Format) -> Result<Vec<u8>, BoxError> {
    match to {
        Format::Woff => woff::encode(&sfnt),
        Format::Woff2 => Ok(ttf2woff2::encode(
            &sfnt,
            BrotliQuality::from(WOFF2_QUALITY),
        )?),
        Format::Eot => eot::write(&sfnt),
        _ => Ok(sfnt),
    }
}
