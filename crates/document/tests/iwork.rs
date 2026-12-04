use std::io::{Cursor, Write};

use crunch_testing::{Format, insta};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn markdown(input: &[u8], from: Format) -> String {
    crunch_document::convert(input, from, Format::Markdown).map_or_else(
        |error| format!("error: {error}"),
        |markdown| String::from_utf8_lossy(&markdown).into_owned(),
    )
}

fn package(name: &str, xml: &str) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(name, SimpleFileOptions::default()).unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn pages_body_text_keeps_headings() {
    insta::assert_snapshot!(markdown(
        include_bytes!("fixtures/sample.pages"),
        Format::Pages
    ));
}

#[test]
fn keynote_slides_become_sections() {
    insta::assert_snapshot!(markdown(include_bytes!("fixtures/sample.key"), Format::Key));
}

#[test]
fn legacy_pages_reads_only_the_body() {
    let xml = r#"<sl:document xmlns:sl="sl" xmlns:sf="sf">
        <sf:section-prototypes><sf:text-storage sf:kind="body"><sf:p>Template</sf:p></sf:text-storage></sf:section-prototypes>
        <sf:headers><sf:header><sf:text-storage><sf:p>Header</sf:p></sf:text-storage></sf:header></sf:headers>
        <sf:text-storage sf:kind="body"><sf:text-body>
            <sf:p>First<sf:br/>line &amp; more</sf:p><sf:p>Second<sf:tab/>column</sf:p>
        </sf:text-body></sf:text-storage>
    </sl:document>"#;
    insta::assert_snapshot!(markdown(&package("index.xml", xml), Format::Pages));
}

#[test]
fn legacy_keynote_skips_masters_and_notes() {
    let xml = r#"<key:presentation xmlns:key="key" xmlns:sf="sf">
        <key:master-slides><key:master-slide><sf:p>Master title</sf:p></key:master-slide></key:master-slides>
        <key:slide-list>
            <key:slide><key:title-placeholder><sf:p>Opening</sf:p></key:title-placeholder>
                <key:notes><sf:p>Speaker note</sf:p></key:notes></key:slide>
            <key:slide><key:body-placeholder><sf:p>Closing</sf:p></key:body-placeholder></key:slide>
        </key:slide-list>
    </key:presentation>"#;
    insta::assert_snapshot!(markdown(&package("index.apxl", xml), Format::Key));
}

#[test]
fn iwork_rejects_packages_without_archives() {
    insta::assert_snapshot!(markdown(&package("readme.txt", "hello"), Format::Pages));
}
