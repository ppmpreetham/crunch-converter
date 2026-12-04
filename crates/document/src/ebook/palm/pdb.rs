use crunch_core::BoxError;

use super::database::Database;
use super::pml;
use crate::ebook::binary::be16;
use crate::ebook::codec::{palmdoc, windows1252, zlib};
use crate::markup::{self, Markup};

const PALM_DOC: &[u8] = b"TEXtREAd";
const EREADER: &[u8] = b"PNRdPPrs";
const EREADER_LEGACY: &[u8] = b"PNPdPPrs";
const ZTXT: &[u8] = b"zTXTGPlm";

const UNCOMPRESSED: usize = 1;
const PALM_DOC_COMPRESSION: usize = 2;
const PALM_DOC_HUFF: usize = 258;
const ZLIB_COMPRESSION: usize = 10;
const EREADER_DRM: [usize; 2] = [260, 272];
const DROPBOOK_HEADER: usize = 132;
const MAKEBOOK_HEADERS: [usize; 2] = [116, 202];
const MAKEBOOK_VERSIONS: [usize; 2] = [2, 4];
const MAKEBOOK_MASK: u8 = 0xa5;
const ZTXT_MIN_VERSION: usize = 0x0128;
const FOOTNOTES_TITLE: &str = "<h1>Footnotes</h1>\n";
const SIDEBARS_TITLE: &str = "<h1>Sidebar</h1>\n";

#[derive(Clone, Copy)]
enum Packing {
    Stored,
    PalmDoc,
    Zlib,
    MaskedPalmDoc,
}

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let database = Database::open(input)?;
    match database.kind()? {
        PALM_DOC => palm_doc(&database),
        EREADER | EREADER_LEGACY => ereader(&database),
        ZTXT => ztxt(&database),
        kind => Err(format!(
            "unsupported Palm database type {}",
            String::from_utf8_lossy(kind)
        )
        .into()),
    }
}

fn palm_doc(database: &Database<'_>) -> Result<String, BoxError> {
    let header = database.record(0)?;
    let packing = match be16(header, 0)? {
        UNCOMPRESSED => Packing::Stored,
        PALM_DOC_COMPRESSION | PALM_DOC_HUFF => Packing::PalmDoc,
        other => return Err(format!("unknown PalmDoc compression {other}").into()),
    };
    let text = records(database, 1..=be16(header, 8)?, packing)?;
    markup::read(&windows1252::decode_guess(&text), Markup::Text)
}

fn ztxt(database: &Database<'_>) -> Result<String, BoxError> {
    let header = database.record(0)?;
    if be16(header, 0)? < ZTXT_MIN_VERSION {
        return Err("zTXT versions before 1.40 are not supported".into());
    }
    let stream = records(database, 1..=be16(header, 2)?, Packing::Stored)?;
    markup::read(
        &windows1252::decode_guess(&zlib::inflate(&stream)?),
        Markup::Text,
    )
}

fn ereader(database: &Database<'_>) -> Result<String, BoxError> {
    let header = database.record(0)?;
    let html = match header.len() {
        DROPBOOK_HEADER => dropbook(database, header)?,
        size if MAKEBOOK_HEADERS.contains(&size) => makebook(database, header)?,
        size => return Err(format!("unsupported eReader header size {size}").into()),
    };
    markup::read(&html, Markup::Html)
}

fn dropbook(database: &Database<'_>, header: &[u8]) -> Result<String, BoxError> {
    let packing = match be16(header, 0)? {
        PALM_DOC_COMPRESSION => Packing::PalmDoc,
        ZLIB_COMPRESSION => Packing::Zlib,
        code if EREADER_DRM.contains(&code) => {
            return Err("this eReader book is DRM protected".into());
        }
        code => return Err(format!("unknown eReader compression {code}").into()),
    };
    let pages = be16(header, 12)?.saturating_sub(1);
    let mut html = pml::to_html(&windows1252::decode(&records(
        database,
        1..=pages,
        packing,
    )?));
    [(28, 48, FOOTNOTES_TITLE), (30, 50, SIDEBARS_TITLE)]
        .into_iter()
        .try_for_each(|(count, offset, title)| {
            let notes = be16(header, offset)? + 1..be16(header, offset)? + be16(header, count)?;
            if !notes.is_empty() {
                html.push_str(title);
            }
            notes.into_iter().try_for_each(|index| {
                let note = records(database, index..=index, packing)?;
                html.push_str(&pml::to_html(&windows1252::decode(&note)));
                Ok::<_, BoxError>(())
            })
        })?;
    Ok(html)
}

fn makebook(database: &Database<'_>, header: &[u8]) -> Result<String, BoxError> {
    let version = be16(header, 0)?;
    if !MAKEBOOK_VERSIONS.contains(&version) {
        return Err(format!("unknown eReader version {version}").into());
    }
    let pages = be16(header, 8)?.saturating_sub(1);
    Ok(pml::to_html(&windows1252::decode(&records(
        database,
        1..=pages,
        Packing::MaskedPalmDoc,
    )?)))
}

fn records(
    database: &Database<'_>,
    range: impl IntoIterator<Item = usize>,
    packing: Packing,
) -> Result<Vec<u8>, BoxError> {
    range
        .into_iter()
        .take_while(|&index| index < database.count())
        .try_fold(Vec::new(), |mut text, index| {
            let record = database.record(index)?;
            match packing {
                Packing::Stored => text.extend_from_slice(record),
                Packing::PalmDoc => text.extend(palmdoc::decompress(record)),
                Packing::Zlib => text.extend(zlib::inflate(record)?),
                Packing::MaskedPalmDoc => text.extend(palmdoc::decompress(
                    &record
                        .iter()
                        .map(|value| value ^ MAKEBOOK_MASK)
                        .collect::<Vec<_>>(),
                )),
            }
            Ok(text)
        })
}
