use crunch_core::BoxError;
use quick_xml::escape::escape;
use quick_xml::events::BytesStart;

use crate::container::{Dialect, extract};
use crate::flow::{Block, Flow, Style};
use crate::markdown::Kind;

const DIALECT: Dialect = Dialect {
    paragraphs: &[b"p", b"v", b"subtitle", b"text-author"],
    text: None,
    marks: &[],
    classify,
};

fn classify(element: &BytesStart<'_>) -> Option<Kind> {
    match element.local_name().as_ref() {
        b"title" => Some(Kind::Heading(2)),
        b"subtitle" => Some(Kind::Heading(3)),
        _ => None,
    }
}

pub fn read(xml: &str) -> Result<String, BoxError> {
    let mut markdown = String::new();
    extract(xml, &DIALECT, &mut markdown)?;
    Ok(markdown)
}

pub fn write(flow: &Flow) -> String {
    let mut book = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<FictionBook xmlns=\"http://www.gribuser.ru/xml/fictionbook/2.0\">\n<description><title-info><book-title>",
    );
    book.push_str(&escape(flow.title()));
    book.push_str("</book-title><lang>en</lang></title-info></description>\n<body><section>\n");
    flow.sections().for_each(|section| {
        let (open, close) = match section.block {
            Block::Heading(_) => ("<title><p>", "</p></title>\n"),
            Block::Quote => ("<cite><p>", "</p></cite>\n"),
            Block::Paragraph | Block::Item | Block::Code => ("<p>", "</p>\n"),
        };
        book.push_str(open);
        section
            .runs()
            .for_each(|(style, text)| push_run(&mut book, style, text));
        book.push_str(close);
    });
    book.push_str("</section></body>\n</FictionBook>\n");
    book
}

fn push_run(book: &mut String, style: Style, text: &str) {
    let tags = [
        (style.bold, "strong"),
        (style.italic, "emphasis"),
        (style.code, "code"),
    ];
    tags.iter()
        .filter(|(enabled, _)| *enabled)
        .for_each(|(_, tag)| {
            book.push('<');
            book.push_str(tag);
            book.push('>');
        });
    book.push_str(&escape(text));
    tags.iter()
        .rev()
        .filter(|(enabled, _)| *enabled)
        .for_each(|(_, tag)| {
            book.push_str("</");
            book.push_str(tag);
            book.push('>');
        });
}
