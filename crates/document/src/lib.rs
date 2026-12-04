mod config;
mod container;
mod ebook;
mod flow;
mod markdown;
mod markup;
mod office;
mod pdf;
mod sink;
mod source;

use crunch_core::{BoxError, ConvertError, Format};

pub use office::{StarCell, read_calc as read_star_calc};

#[must_use]
pub fn reads(format: Format) -> bool {
    source::source(format).is_some()
}

#[must_use]
pub fn writes(format: Format) -> bool {
    sink::sink(format).is_some()
}

pub fn convert(input: &[u8], from: Format, to: Format) -> Result<Vec<u8>, ConvertError> {
    let (Some(source), Some(sink)) = (source::source(from), sink::sink(to)) else {
        return Err(ConvertError::Unsupported { from, to });
    };
    let markdown = source::read(input, source).map_err(ConvertError::read(from))?;
    sink::write(&markdown, sink).map_err(ConvertError::write(to))
}

pub fn write(markdown: &str, to: Format) -> Result<Vec<u8>, BoxError> {
    sink::write(
        markdown,
        sink::sink(to).ok_or("this document format has no writer")?,
    )
}
