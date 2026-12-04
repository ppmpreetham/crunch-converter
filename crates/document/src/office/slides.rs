use std::fmt::Write;

use crunch_core::BoxError;

use crate::container::Package;
use crate::container::{Dialect, extract};

const DIALECT: Dialect = Dialect {
    paragraphs: &[b"p"],
    text: Some(b"t"),
    marks: &[(b"br", "\n")],
    classify: |_| None,
};

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let mut markdown = String::new();
    Package::open(input)?
        .numbered(1, |index| format!("ppt/slides/slide{index}.xml"))
        .try_for_each(|(index, xml)| {
            write!(markdown, "## Slide {index}\n\n")?;
            extract(&xml, &DIALECT, &mut markdown)
        })?;
    Ok(markdown)
}
