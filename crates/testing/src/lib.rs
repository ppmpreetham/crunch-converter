mod macros;

pub use crunch_core::Format;
pub use indoc::indoc;
pub use insta;

use crunch_core::ConvertError;

pub fn chain(
    input: &[u8],
    convert: impl Fn(&[u8], Format, Format) -> Result<Vec<u8>, ConvertError>,
    formats: &[Format],
) -> String {
    formats
        .windows(2)
        .try_fold(input.to_vec(), |bytes, pair| {
            convert(&bytes, pair[0], pair[1])
        })
        .map_or_else(
            |error| format!("error: {error}"),
            |bytes| String::from_utf8_lossy(&bytes).into_owned(),
        )
}
