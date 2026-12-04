use std::fmt::Write;

use crunch_core::BoxError;
use quick_xml::escape::escape;
use quick_xml::events::BytesStart;

use crate::config::{BULLET, MIMETYPE, MONO_FONT};
use crate::container::{Dialect, attribute, extract};
use crate::container::{Package, pack};
use crate::flow::{Block, Flow, Section, Style};
use crate::markdown::Kind;

const DIALECT: Dialect = Dialect {
    paragraphs: &[b"p", b"h"],
    text: None,
    marks: &[(b"tab", "\t"), (b"line-break", "\n"), (b"s", " ")],
    classify,
};

const MEDIA_TYPE: &str = "application/vnd.oasis.opendocument.text";

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">
<manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/>
<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>
"#;

const CONTENT_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" office:version="1.3">
<office:automatic-styles>
<style:style style:name="B" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
<style:style style:name="I" style:family="text"><style:text-properties fo:font-style="italic"/></style:style>
<style:style style:name="BI" style:family="text"><style:text-properties fo:font-weight="bold" fo:font-style="italic"/></style:style>
<style:style style:name="Quote" style:family="paragraph"><style:paragraph-properties fo:margin-left="1cm"/></style:style>
"#;

const CONTENT_TAIL: &str = "</office:text>\n</office:body>\n</office:document-content>\n";

fn classify(element: &BytesStart<'_>) -> Option<Kind> {
    match element.local_name().as_ref() {
        b"h" => attribute(element, b"outline-level")
            .and_then(|level| level.parse().ok())
            .map(Kind::Heading),
        b"list-item" => Some(Kind::Item),
        _ => None,
    }
}

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let mut markdown = String::new();
    extract(
        &Package::open(input)?.text("content.xml")?,
        &DIALECT,
        &mut markdown,
    )?;
    Ok(markdown)
}

pub fn write(flow: &Flow) -> Result<Vec<u8>, BoxError> {
    let mut content = String::from(CONTENT_HEAD);
    (1..=6).try_for_each(|level: u8| {
        writeln!(
            content,
            r#"<style:style style:name="H{level}" style:family="paragraph"><style:text-properties fo:font-size="{}pt" fo:font-weight="bold"/></style:style>"#,
            Block::Heading(level).points()
        )
    })?;
    writeln!(
        content,
        r#"<style:style style:name="C" style:family="text"><style:text-properties fo:font-family="{MONO_FONT}"/></style:style>"#
    )?;
    content.push_str("</office:automatic-styles>\n<office:body>\n<office:text>\n");
    flow.sections()
        .try_for_each(|section| push_section(&mut content, &section))?;
    content.push_str(CONTENT_TAIL);
    pack([
        (MIMETYPE, MEDIA_TYPE.as_bytes()),
        ("META-INF/manifest.xml", MANIFEST.as_bytes()),
        ("content.xml", content.as_bytes()),
    ])
}

fn push_section(content: &mut String, section: &Section<'_>) -> std::fmt::Result {
    match section.block {
        Block::Heading(level) => write!(
            content,
            r#"<text:h text:outline-level="{level}" text:style-name="H{level}">"#
        )?,
        Block::Item => write!(content, "<text:p>{BULLET}")?,
        Block::Quote => content.push_str(r#"<text:p text:style-name="Quote">"#),
        Block::Paragraph | Block::Code => content.push_str("<text:p>"),
    }
    section.runs().try_for_each(|(style, text)| {
        let code = Style {
            code: true,
            ..style
        };
        push_run(
            content,
            if section.block == Block::Code {
                code
            } else {
                style
            },
            text,
        )
    })?;
    content.push_str(match section.block {
        Block::Heading(_) => "</text:h>\n",
        _ => "</text:p>\n",
    });
    Ok(())
}

fn push_run(content: &mut String, style: Style, text: &str) -> std::fmt::Result {
    let span = match style {
        Style { code: true, .. } => Some("C"),
        Style {
            bold: true,
            italic: true,
            ..
        } => Some("BI"),
        Style { bold: true, .. } => Some("B"),
        Style { italic: true, .. } => Some("I"),
        Style { .. } => None,
    };
    if let Some(name) = span {
        write!(content, r#"<text:span text:style-name="{name}">"#)?;
    }
    text.split('\n').enumerate().for_each(|(index, line)| {
        if index > 0 {
            content.push_str("<text:line-break/>");
        }
        content.push_str(&escape(line));
    });
    if span.is_some() {
        content.push_str("</text:span>");
    }
    Ok(())
}
