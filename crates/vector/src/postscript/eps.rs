use crunch_core::BoxError;

use super::{bounding_box, render};
use crate::bytes::{slice, usize_le};

const DOS_EPS_MAGIC: &[u8] = b"\xC5\xD0\xD3\xC6";

fn postscript_section(input: &[u8]) -> Result<&[u8], BoxError> {
    if input.starts_with(DOS_EPS_MAGIC) {
        return slice(input, usize_le(input, 4)?, usize_le(input, 8)?);
    }
    Ok(input)
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    let source = postscript_section(input)?;
    if !source.starts_with(b"%!") {
        return Err("this is not an Encapsulated PostScript file".into());
    }
    render(source, bounding_box(source))
}
