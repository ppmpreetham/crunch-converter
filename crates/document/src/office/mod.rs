mod abiword;
mod compound;
mod hangul;
mod iwork;
mod lwp;
mod open_document;
mod powerpoint97;
mod r#pub;
mod slides;
mod star;
mod word;
mod word97;
mod wpd;

use std::io::Read;

use crunch_core::BoxError;
use flate2::read::GzDecoder;

use crate::flow::Flow;

pub use star::{Cell as StarCell, read_calc};

#[derive(Clone, Copy)]
pub enum Reader {
    Word,
    Word97,
    OpenDocument,
    Slides,
    PowerPoint97,
    Hangul,
    HangulBinary,
    AbiWord,
    ZippedAbiWord,
    WordPerfect,
    Publisher,
    StarWriter,
    StarDraw,
    WordPro,
    Pages,
    Keynote,
}

#[derive(Clone, Copy)]
pub enum Writer {
    Word,
    OpenDocument,
}

pub fn read(input: &[u8], reader: Reader) -> Result<String, BoxError> {
    match reader {
        Reader::Word => word::read(input),
        Reader::Word97 => word97::read(input),
        Reader::OpenDocument => open_document::read(input),
        Reader::Slides => slides::read(input),
        Reader::PowerPoint97 => powerpoint97::read(input),
        Reader::Hangul => hangul::read(input),
        Reader::HangulBinary => hangul::read_binary(input),
        Reader::AbiWord => abiword::read(&String::from_utf8_lossy(input)),
        Reader::ZippedAbiWord => {
            let mut xml = String::new();
            GzDecoder::new(input).read_to_string(&mut xml)?;
            abiword::read(&xml)
        }
        Reader::WordPerfect => wpd::read(input),
        Reader::Publisher => r#pub::read(input),
        Reader::StarWriter => star::read_writer(input),
        Reader::StarDraw => star::read_draw(input),
        Reader::WordPro => lwp::read(input),
        Reader::Pages => iwork::read_pages(input),
        Reader::Keynote => iwork::read_keynote(input),
    }
}

pub fn write(markdown: &str, writer: Writer) -> Result<Vec<u8>, BoxError> {
    let flow = Flow::parse(markdown);
    match writer {
        Writer::Word => word::write(&flow),
        Writer::OpenDocument => open_document::write(&flow),
    }
}
