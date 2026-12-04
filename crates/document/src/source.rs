use crunch_core::{BoxError, Format};

use crate::markup::{self, Markup};
use crate::{ebook, office, pdf};

#[derive(Clone, Copy)]
pub enum Source {
    Markup(Markup),
    Office(office::Reader),
    Ebook(ebook::Reader),
    Pdf,
}

pub fn source(format: Format) -> Option<Source> {
    Some(match format {
        Format::Markdown | Format::Rst => Source::Markup(Markup::Markdown),
        Format::Txt => Source::Markup(Markup::Text),
        Format::Html => Source::Markup(Markup::Html),
        Format::Tex => Source::Markup(Markup::Tex),
        Format::Rtf => Source::Markup(Markup::Rtf),
        Format::Docx => Source::Office(office::Reader::Word),
        Format::Doc | Format::Wps => Source::Office(office::Reader::Word97),
        Format::Odt | Format::Odp => Source::Office(office::Reader::OpenDocument),
        Format::Pptx => Source::Office(office::Reader::Slides),
        Format::Ppt | Format::Dps => Source::Office(office::Reader::PowerPoint97),
        Format::Hwpx => Source::Office(office::Reader::Hangul),
        Format::Hwp => Source::Office(office::Reader::HangulBinary),
        Format::Abw => Source::Office(office::Reader::AbiWord),
        Format::Zabw => Source::Office(office::Reader::ZippedAbiWord),
        Format::Wpd => Source::Office(office::Reader::WordPerfect),
        Format::Pub => Source::Office(office::Reader::Publisher),
        Format::Sdw => Source::Office(office::Reader::StarWriter),
        Format::Sda => Source::Office(office::Reader::StarDraw),
        Format::Lwp => Source::Office(office::Reader::WordPro),
        Format::Pages => Source::Office(office::Reader::Pages),
        Format::Key => Source::Office(office::Reader::Keynote),
        Format::Epub => Source::Ebook(ebook::Reader::Epub),
        Format::Fb2 => Source::Ebook(ebook::Reader::FictionBook),
        Format::Mobi => Source::Ebook(ebook::Reader::Mobi),
        Format::Htmlz => Source::Ebook(ebook::Reader::Htmlz),
        Format::Txtz => Source::Ebook(ebook::Reader::Txtz),
        Format::Pdb => Source::Ebook(ebook::Reader::PalmDatabase),
        Format::Pml => Source::Ebook(ebook::Reader::PalmMarkup),
        Format::Rb => Source::Ebook(ebook::Reader::RocketBook),
        Format::Tcr => Source::Ebook(ebook::Reader::Psion),
        Format::Snb => Source::Ebook(ebook::Reader::Bambook),
        Format::Lrf => Source::Ebook(ebook::Reader::BroadBand),
        Format::Chm => Source::Ebook(ebook::Reader::CompiledHelp),
        Format::Lit => Source::Ebook(ebook::Reader::MicrosoftLit),
        Format::Oeb => Source::Ebook(ebook::Reader::OpenEbook),
        Format::Azw3 => Source::Ebook(ebook::Reader::Kindle),
        Format::Pdf => Source::Pdf,
        _ => return None,
    })
}

pub fn read(input: &[u8], source: Source) -> Result<String, BoxError> {
    match source {
        Source::Markup(kind) => markup::read(&String::from_utf8_lossy(input), kind),
        Source::Office(reader) => office::read(input, reader),
        Source::Ebook(reader) => ebook::read(input, reader),
        Source::Pdf => pdf::read(input),
    }
}
