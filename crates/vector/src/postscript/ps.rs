use crunch_core::BoxError;

use super::{bounding_box, render};

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    if !input.starts_with(b"%!") {
        return Err("this is not a PostScript file".into());
    }
    render(input, bounding_box(input))
}
