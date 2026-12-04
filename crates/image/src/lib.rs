mod comic;
mod config;
mod decode;
mod djvu;
mod encode;
mod pcd;
mod xcf;

use crunch_core::{BoxError, ConvertError, Format};
use image::DynamicImage;

use comic::{Book, book};
use decode::{Source, decode, source};
use encode::{Sink, sink};

#[derive(Clone, Copy)]
enum Input {
    Picture(Source),
    Book(Book),
}

fn input(format: Format) -> Option<Input> {
    source(format)
        .map(Input::Picture)
        .or_else(|| book(format).map(Input::Book))
}

#[must_use]
pub fn reads(format: Format) -> bool {
    input(format).is_some()
}

#[must_use]
pub fn writes(format: Format) -> bool {
    sink(format).is_some()
}

pub fn convert(bytes: &[u8], from: Format, to: Format) -> Result<Vec<u8>, ConvertError> {
    match (input(from), sink(to)) {
        (Some(Input::Book(book)), Some(Sink::Pdf)) => {
            comic::to_pdf(bytes, book).map_err(ConvertError::read(from))
        }
        (Some(input), Some(sink)) => {
            let image = picture(bytes, input).map_err(ConvertError::read(from))?;
            encode::encode(&image, sink).map_err(ConvertError::write(to))
        }
        _ => Err(ConvertError::Unsupported { from, to }),
    }
}

pub fn encode(image: &DynamicImage, to: Format) -> Result<Vec<u8>, BoxError> {
    encode::encode(image, sink(to).ok_or("this image format has no encoder")?)
}

fn picture(bytes: &[u8], input: Input) -> Result<DynamicImage, BoxError> {
    match input {
        Input::Picture(source) => decode(bytes, source),
        Input::Book(book) => comic::cover(bytes, book),
    }
}
