mod alz;
mod bytes;
mod codec;
mod config;
mod dmg;
mod entries;
mod iso;
mod lzo;
mod newc;
mod read;
mod rpm;
mod rz;
mod write;

use crunch_core::{ConvertError, Format};

pub use entries::Entries;

#[must_use]
pub fn reads(format: Format) -> bool {
    read::source(format).is_some()
}

#[must_use]
pub fn writes(format: Format) -> bool {
    write::sink(format).is_some()
}

pub fn convert(input: &[u8], from: Format, to: Format) -> Result<Vec<u8>, ConvertError> {
    let (Some(source), Some(sink)) = (read::source(from), write::sink(to)) else {
        return Err(ConvertError::Unsupported { from, to });
    };
    let entries = read::read(input, source).map_err(ConvertError::read(from))?;
    write::write(&entries, sink).map_err(ConvertError::write(to))
}

pub fn unpack(input: &[u8], from: Format) -> Result<Entries, ConvertError> {
    let source = read::source(from).ok_or(ConvertError::Read {
        format: from,
        source: "this archive format has no reader".into(),
    })?;
    read::read(input, source).map_err(ConvertError::read(from))
}
