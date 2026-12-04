mod domain;
mod media;

use crunch_core::{ConvertError, Format};
use strum::{IntoEnumIterator, IntoStaticStr};

pub use media::ffmpeg_arguments;

#[derive(Clone, Copy, Debug, PartialEq, Eq, IntoStaticStr)]
#[strum(serialize_all = "lowercase")]
pub enum Engine {
    Native,
    Ffmpeg,
}

pub fn engines(from: Format, to: Format) -> impl Iterator<Item = Engine> {
    let distinct = from != to;
    [
        (distinct && domain::find(from, to).is_some()).then_some(Engine::Native),
        (distinct && media::handles(from, to)).then_some(Engine::Ffmpeg),
    ]
    .into_iter()
    .flatten()
}

pub fn targets(from: Format) -> impl Iterator<Item = Format> {
    Format::iter().filter(move |&to| engines(from, to).next().is_some())
}

pub fn convert(input: &[u8], from: Format, to: Format) -> Result<Vec<u8>, ConvertError> {
    match domain::find(from, to) {
        Some(domain) => domain.convert(input, from, to),
        None if media::handles(from, to) => Err(ConvertError::External { from, to }),
        None => Err(ConvertError::Unsupported { from, to }),
    }
}
