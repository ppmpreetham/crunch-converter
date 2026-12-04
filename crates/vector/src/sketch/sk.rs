use crunch_core::BoxError;

use super::literal::Literal;
use super::{Dialect, render};
use crate::svg::Rgb;

pub struct Sketch;

impl Dialect for Sketch {
    const MAGIC: &'static str = "##Sketch";

    fn color(value: &Literal) -> Option<Rgb> {
        let Literal::List(channels) = value else {
            return None;
        };
        match channels.as_slice() {
            [red, green, blue, ..] => Some(Rgb::from_unit(
                red.number()?,
                green.number()?,
                blue.number()?,
            )),
            _ => None,
        }
    }

    fn text(value: &Literal, _lines: &mut dyn Iterator<Item = &str>) -> String {
        value.text().unwrap_or_default().to_owned()
    }
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    render::<Sketch>(input)
}
