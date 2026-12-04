use crunch_testing::{Format, insta};

fn markdown(input: &[u8], from: Format) -> String {
    crunch_document::convert(input, from, Format::Markdown).map_or_else(
        |error| format!("error: {error}"),
        |markdown| String::from_utf8_lossy(&markdown).into_owned(),
    )
}

#[test]
fn word_97_documents_keep_paragraphs() {
    insta::assert_snapshot!(markdown(include_bytes!("fixtures/sample.doc"), Format::Doc));
}

#[test]
fn powerpoint_97_slides_become_sections() {
    insta::assert_snapshot!(markdown(include_bytes!("fixtures/sample.ppt"), Format::Ppt));
}
