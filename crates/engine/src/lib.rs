mod domain;
mod media;

use crunch_core::{ConvertError, Format};
use strum::IntoEnumIterator;

pub use domain::Domain;
pub use media::ffmpeg_arguments;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Native(Domain),
    Ffmpeg,
}

pub fn routes(from: Format, to: Format) -> impl Iterator<Item = Route> {
    let distinct = from != to;
    [
        domain::find(from, to)
            .filter(|_| distinct)
            .map(Route::Native),
        (distinct && media::handles(from, to)).then_some(Route::Ffmpeg),
    ]
    .into_iter()
    .flatten()
}

pub fn targets(from: Format) -> impl Iterator<Item = Format> {
    Format::iter().filter(move |&to| routes(from, to).next().is_some())
}

pub fn convert(input: &[u8], from: Format, to: Format) -> Result<Vec<u8>, ConvertError> {
    match domain::find(from, to) {
        Some(domain) => domain.convert(input, from, to),
        None if media::handles(from, to) => Err(ConvertError::External { from, to }),
        None => Err(ConvertError::Unsupported { from, to }),
    }
}
