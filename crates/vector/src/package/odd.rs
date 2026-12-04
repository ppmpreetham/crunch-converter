use crunch_core::BoxError;

use super::open_document;

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    open_document::to_svg(input)
}
