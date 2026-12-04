mod binary;
pub(crate) mod codec;
mod epub;
mod fiction_book;
mod kindle;
mod lrf;
mod microsoft;
mod oeb;
mod opf;
mod palm;
mod rb;
mod snb;
mod tcr;

use crunch_core::BoxError;
use mobi::Mobi;

use self::codec::windows1252;
use crate::container::{Package, pack};
use crate::flow::Flow;
use crate::markup::{self, Markup};

#[derive(Clone, Copy)]
pub enum Reader {
    Epub,
    FictionBook,
    Mobi,
    Htmlz,
    Txtz,
    PalmDatabase,
    PalmMarkup,
    RocketBook,
    Psion,
    Bambook,
    BroadBand,
    CompiledHelp,
    MicrosoftLit,
    OpenEbook,
    Kindle,
}

#[derive(Clone, Copy)]
pub enum Writer {
    Epub,
    FictionBook,
    Htmlz,
    Txtz,
}

pub fn read(input: &[u8], reader: Reader) -> Result<String, BoxError> {
    match reader {
        Reader::Epub => epub::read(input),
        Reader::FictionBook => fiction_book::read(&String::from_utf8_lossy(input)),
        Reader::Mobi => markup::read(
            &Mobi::from_read(input)?.content_as_string_lossy(),
            Markup::Html,
        ),
        Reader::Htmlz => markup::read(&Package::open(input)?.text("index.html")?, Markup::Html),
        Reader::Txtz => markup::read(&Package::open(input)?.text("index.txt")?, Markup::Text),
        Reader::PalmDatabase => palm::read_database(input),
        Reader::PalmMarkup => palm::read_markup(&windows1252::decode_guess(input)),
        Reader::RocketBook => rb::read(input),
        Reader::Psion => tcr::read(input),
        Reader::Bambook => snb::read(input),
        Reader::BroadBand => lrf::read(input),
        Reader::CompiledHelp => microsoft::read_help(input),
        Reader::MicrosoftLit => microsoft::read_reader(input),
        Reader::OpenEbook => oeb::read(input),
        Reader::Kindle => kindle::read(input),
    }
}

pub fn write(markdown: &str, writer: Writer) -> Result<Vec<u8>, BoxError> {
    match writer {
        Writer::Epub => epub::write(markdown, Flow::parse(markdown).title()),
        Writer::FictionBook => Ok(fiction_book::write(&Flow::parse(markdown)).into_bytes()),
        Writer::Htmlz => pack([(
            "index.html",
            markup::write(markdown, Markup::Html)?.as_bytes(),
        )]),
        Writer::Txtz => pack([(
            "index.txt",
            markup::write(markdown, Markup::Text)?.as_bytes(),
        )]),
    }
}
