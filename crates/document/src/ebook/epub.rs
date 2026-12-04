use crunch_core::BoxError;
use quick_xml::escape::escape;

use super::opf;
use crate::config::MIMETYPE;
use crate::container::{Package, attributes, pack};
use crate::markup::push_body;

const CONTAINER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>
"#;

const PACKAGE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:crunch:document</dc:identifier><dc:title>{title}</dc:title><dc:language>en</dc:language><meta property="dcterms:modified">2000-01-01T00:00:00Z</meta></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="text" href="text.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="text"/></spine></package>
"#;

const NAVIGATION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>{title}</title></head><body><nav epub:type="toc"><ol><li><a href="text.xhtml">{title}</a></li></ol></nav></body></html>
"#;

const TEXT_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>{title}</title></head><body>
"#;

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let mut package = Package::open(input)?;
    let root = attributes(
        &package.text("META-INF/container.xml")?,
        b"rootfile",
        b"full-path",
    )?
    .into_iter()
    .next()
    .ok_or("the epub has no package document")?;
    opf::read(&mut package, &root)
}

pub fn write(markdown: &str, title: &str) -> Result<Vec<u8>, BoxError> {
    let title = escape(title);
    let mut text = TEXT_HEAD.replace("{title}", &title);
    push_body(&mut text, markdown);
    text.push_str("</body></html>\n");
    pack([
        (MIMETYPE, b"application/epub+zip".as_slice()),
        ("META-INF/container.xml", CONTAINER.as_bytes()),
        (
            "OEBPS/content.opf",
            PACKAGE.replace("{title}", &title).as_bytes(),
        ),
        (
            "OEBPS/nav.xhtml",
            NAVIGATION.replace("{title}", &title).as_bytes(),
        ),
        ("OEBPS/text.xhtml", text.as_bytes()),
    ])
}
