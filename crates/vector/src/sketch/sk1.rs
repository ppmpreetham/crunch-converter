use crunch_core::BoxError;

use super::literal::Literal;
use super::{Dialect, render};
use crate::config::MAX_RECORDS;
use crate::number::to_i32;
use crate::svg::Rgb;

const UNICODE_ESCAPE: &str = "\\u";

pub struct Sk1;

fn channels(values: &[Literal]) -> Option<Vec<f64>> {
    values.iter().map(Literal::number).collect()
}

fn decode(text: &str) -> String {
    if !text.contains(UNICODE_ESCAPE) {
        return text.to_owned();
    }
    text.split(UNICODE_ESCAPE)
        .skip(1)
        .filter_map(|code| u32::from_str_radix(code.trim(), 16).ok())
        .filter_map(char::from_u32)
        .collect()
}

impl Dialect for Sk1 {
    const MAGIC: &'static str = "##sK1";

    fn color(value: &Literal) -> Option<Rgb> {
        let Literal::List(parts) = value else {
            return None;
        };
        let (space, rest) = parts.split_first()?;
        match space.text()? {
            "RGB" => match channels(rest.get(..3)?)?.as_slice() {
                [red, green, blue] => Some(Rgb::from_unit(*red, *green, *blue)),
                _ => None,
            },
            "CMYK" => match channels(rest.get(..4)?)?.as_slice() {
                [cyan, magenta, yellow, black] => Some(Rgb::cmyk(*cyan, *magenta, *yellow, *black)),
                _ => None,
            },
            "SPOT" => match channels(rest.get(2..5)?)?.as_slice() {
                [red, green, blue] => Some(Rgb::from_unit(*red, *green, *blue)),
                _ => None,
            },
            _ => None,
        }
    }

    fn text(value: &Literal, lines: &mut dyn Iterator<Item = &str>) -> String {
        match value {
            Literal::Number(count) => {
                let count = usize::try_from(to_i32(*count).unwrap_or(0))
                    .unwrap_or(0)
                    .min(MAX_RECORDS);
                lines.take(count).collect::<Vec<_>>().join("\n")
            }
            other => decode(other.text().unwrap_or_default()),
        }
    }
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    render::<Sk1>(input)
}
