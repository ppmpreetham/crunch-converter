use std::io::Cursor;

use crunch_core::BoxError;
use docx_rs::{Docx, Paragraph, Run, RunFonts, Style as DocxStyle, StyleType};
use quick_xml::events::BytesStart;

use crate::config::{BULLET, MONO_FONT};
use crate::container::Package;
use crate::container::{Dialect, attribute, extract};
use crate::flow::{Block, Flow, Section, Style};
use crate::markdown::Kind;

const DIALECT: Dialect = Dialect {
    paragraphs: &[b"p"],
    text: Some(b"t"),
    marks: &[(b"tab", "\t"), (b"br", "\n")],
    classify,
};

fn classify(element: &BytesStart<'_>) -> Option<Kind> {
    match element.local_name().as_ref() {
        b"pStyle" => attribute(element, b"val").and_then(|style| {
            style
                .strip_prefix("Heading")
                .and_then(|level| level.parse().ok())
                .or((style == "Title").then_some(1))
                .map(Kind::Heading)
        }),
        b"numPr" => Some(Kind::Item),
        _ => None,
    }
}

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let mut markdown = String::new();
    extract(
        &Package::open(input)?.text("word/document.xml")?,
        &DIALECT,
        &mut markdown,
    )?;
    Ok(markdown)
}

pub fn write(flow: &Flow) -> Result<Vec<u8>, BoxError> {
    let mut output = Cursor::new(Vec::new());
    flow.sections()
        .fold(heading_styles(Docx::new()), |docx, section| {
            docx.add_paragraph(paragraph(&section))
        })
        .build()
        .pack(&mut output)?;
    Ok(output.into_inner())
}

fn heading_styles(docx: Docx) -> Docx {
    (1..=6).fold(docx, |docx, level: u8| {
        docx.add_style(
            DocxStyle::new(format!("Heading{level}"), StyleType::Paragraph)
                .name(format!("Heading {level}"))
                .size(usize::from(Block::Heading(level).points()) * 2)
                .bold(),
        )
    })
}

fn paragraph(section: &Section<'_>) -> Paragraph {
    let start = match section.block {
        Block::Heading(level) => Paragraph::new().style(&format!("Heading{level}")),
        Block::Item => Paragraph::new().add_run(Run::new().add_text(BULLET)),
        Block::Paragraph | Block::Quote | Block::Code => Paragraph::new(),
    };
    section.runs().fold(start, |paragraph, (style, text)| {
        paragraph.add_run(run(style, section.block == Block::Code, text))
    })
}

fn run(style: Style, code_block: bool, text: &str) -> Run {
    let mono = |run: Run| run.fonts(RunFonts::new().ascii(MONO_FONT).hi_ansi(MONO_FONT));
    [
        (style.bold, Run::bold as fn(Run) -> Run),
        (style.italic, Run::italic),
        (style.code || code_block, mono),
    ]
    .into_iter()
    .fold(Run::new().add_text(text), |run, (enabled, apply)| {
        if enabled { apply(run) } else { run }
    })
}
