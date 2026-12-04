use crunch_core::{BoxError, Format};

use crate::flow::Flow;
use crate::markup::{self, Markup};
use crate::{ebook, office, pdf};

#[derive(Clone, Copy)]
pub enum Sink {
    Markup(Markup),
    Office(office::Writer),
    Ebook(ebook::Writer),
    Pdf,
}

pub fn sink(format: Format) -> Option<Sink> {
    Some(match format {
        Format::Markdown => Sink::Markup(Markup::Markdown),
        Format::Txt => Sink::Markup(Markup::Text),
        Format::Html => Sink::Markup(Markup::Html),
        Format::Tex => Sink::Markup(Markup::Tex),
        Format::Rst => Sink::Markup(Markup::Rst),
        Format::Rtf => Sink::Markup(Markup::Rtf),
        Format::Docx => Sink::Office(office::Writer::Word),
        Format::Odt => Sink::Office(office::Writer::OpenDocument),
        Format::Epub => Sink::Ebook(ebook::Writer::Epub),
        Format::Fb2 => Sink::Ebook(ebook::Writer::FictionBook),
        Format::Htmlz => Sink::Ebook(ebook::Writer::Htmlz),
        Format::Txtz => Sink::Ebook(ebook::Writer::Txtz),
        Format::Pdf => Sink::Pdf,
        _ => return None,
    })
}

pub fn write(markdown: &str, sink: Sink) -> Result<Vec<u8>, BoxError> {
    match sink {
        Sink::Markup(kind) => Ok(markup::write(markdown, kind)?.into_bytes()),
        Sink::Office(writer) => office::write(markdown, writer),
        Sink::Ebook(writer) => ebook::write(markdown, writer),
        Sink::Pdf => Ok(pdf::write(&Flow::parse(markdown))),
    }
}
