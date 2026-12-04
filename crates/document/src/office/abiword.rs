use crunch_core::BoxError;
use quick_xml::events::BytesStart;

use crate::container::{Dialect, attribute, extract};
use crate::markdown::Kind;

const DIALECT: Dialect = Dialect {
    paragraphs: &[b"p"],
    text: None,
    marks: &[(b"br", "\n")],
    classify,
};

fn classify(element: &BytesStart<'_>) -> Option<Kind> {
    (element.local_name().as_ref() == b"p")
        .then(|| {
            attribute(element, b"style")
                .and_then(|style| style.strip_prefix("Heading ")?.parse().ok())
                .map(Kind::Heading)
                .or_else(|| attribute(element, b"listid").map(|_| Kind::Item))
        })
        .flatten()
}

pub fn read(xml: &str) -> Result<String, BoxError> {
    let mut markdown = String::new();
    extract(xml, &DIALECT, &mut markdown)?;
    Ok(markdown)
}
