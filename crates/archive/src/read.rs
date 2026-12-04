use std::io::{Cursor, Read};

use crunch_core::{BoxError, Format};
use mail_parser::MessageParser;
use tar::Archive;
use unarc_rs::unified::ArchiveFormat;

use super::codec::{Codec, decompress};
use super::config::{MAX_ENTRIES, UNNAMED_ENTRY};
use super::entries::Entries;
use super::{alz, dmg, iso, lzo, newc, rpm, rz};

#[derive(Clone, Copy)]
pub enum Source {
    Unarc(ArchiveFormat),
    Stream(Codec),
    Tar(Option<Codec>),
    TarIn(ArchiveFormat),
    Cpio,
    Debian,
    Mail,
    Iso,
    Dmg,
    Rpm,
    Alz,
    Lzo,
    TarLzo,
    Rz,
}

pub fn source(format: Format) -> Option<Source> {
    let unarc = match format {
        Format::SevenZip => ArchiveFormat::SevenZ,
        Format::Ace => ArchiveFormat::Ace,
        Format::Arc => ArchiveFormat::Arc,
        Format::Arj => ArchiveFormat::Arj,
        Format::Bzip2 => ArchiveFormat::Bz2,
        Format::Cab => ArchiveFormat::Cab,
        Format::Gz => ArchiveFormat::Gz,
        Format::Img => ArchiveFormat::Fat,
        Format::Lha => ArchiveFormat::Lha,
        Format::Rar | Format::Cbr => ArchiveFormat::Rar,
        Format::Tar => return Some(Source::Tar(None)),
        Format::TarBzip2 => return Some(Source::Tar(Some(Codec::Bzip2))),
        Format::TarGz => return Some(Source::Tar(Some(Codec::Gzip))),
        Format::TarXz => return Some(Source::Tar(Some(Codec::Xz))),
        Format::TarZ => return Some(Source::TarIn(ArchiveFormat::Z)),
        Format::TarZstd => return Some(Source::Tar(Some(Codec::Zstd))),
        Format::Xz => ArchiveFormat::Xz,
        Format::Z => ArchiveFormat::Z,
        Format::Zip | Format::Cbz => ArchiveFormat::Zip,
        Format::Zstd => ArchiveFormat::Zst,
        Format::Lzma => return Some(Source::Stream(Codec::Lzma)),
        Format::Lz => return Some(Source::Stream(Codec::Lzip)),
        Format::TarSevenZip => return Some(Source::TarIn(ArchiveFormat::SevenZ)),
        Format::Cpio => return Some(Source::Cpio),
        Format::Deb => return Some(Source::Debian),
        Format::Eml => return Some(Source::Mail),
        Format::Iso => return Some(Source::Iso),
        Format::Dmg => return Some(Source::Dmg),
        Format::Rpm => return Some(Source::Rpm),
        Format::Alz => return Some(Source::Alz),
        Format::Lzo => return Some(Source::Lzo),
        Format::TarLzo => return Some(Source::TarLzo),
        Format::Rz => return Some(Source::Rz),
        _ => return None,
    };
    Some(Source::Unarc(unarc))
}

pub fn read(input: &[u8], source: Source) -> Result<Entries, BoxError> {
    match source {
        Source::Unarc(format) => unarc(input, format),
        Source::Stream(codec) => {
            let mut entries = Entries::default();
            entries.push(UNNAMED_ENTRY, decompress(codec, input)?);
            Ok(entries)
        }
        Source::Tar(None) => tar(input),
        Source::Tar(Some(codec)) => tar(&decompress(codec, input)?),
        Source::TarIn(format) => tar(&first(unarc(input, format)?)?),
        Source::Cpio => newc::read(input),
        Source::Debian => debian(input),
        Source::Mail => mail(input),
        Source::Iso => iso::read(input),
        Source::Dmg => dmg::read(input),
        Source::Rpm => rpm::read(input),
        Source::Alz => alz::read(input),
        Source::Lzo => lzo::read(input),
        Source::TarLzo => tar(&first(lzo::read(input)?)?),
        Source::Rz => rz::read(input),
    }
}

fn unarc(input: &[u8], format: ArchiveFormat) -> Result<Entries, BoxError> {
    let mut archive = format.open(Cursor::new(input))?;
    let mut entries = Entries::default();
    while let Some(entry) = archive.next_entry()?
        && entries.len() < MAX_ENTRIES
    {
        if !entry.is_directory() {
            entries.push(entry.name(), archive.read(&entry)?);
        }
    }
    Ok(entries)
}

fn first(entries: Entries) -> Result<Vec<u8>, BoxError> {
    Ok(entries
        .into_contents()
        .next()
        .ok_or("the outer archive holds no tar file")?)
}

fn tar(input: &[u8]) -> Result<Entries, BoxError> {
    let mut archive = Archive::new(input);
    let mut entries = Entries::default();
    for entry in archive.entries()?.take(MAX_ENTRIES) {
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let name = entry.path()?.to_string_lossy().into_owned();
        let mut content = Vec::new();
        entry.read_to_end(&mut content)?;
        entries.push(name, content);
    }
    Ok(entries)
}

fn debian(input: &[u8]) -> Result<Entries, BoxError> {
    let mut archive = ar::Archive::new(input);
    let mut entries = Entries::default();
    while let Some(entry) = archive.next_entry()
        && entries.len() < MAX_ENTRIES
    {
        let mut entry = entry?;
        let name = String::from_utf8_lossy(entry.header().identifier()).into_owned();
        let mut content = Vec::new();
        entry.read_to_end(&mut content)?;
        entries.push(name, content);
    }
    Ok(entries)
}

fn mail(input: &[u8]) -> Result<Entries, BoxError> {
    let message = MessageParser::new()
        .parse(input)
        .ok_or("the message has no headers")?;
    let mut entries = Entries::default();
    if let Some((name, body)) = message
        .body_text(0)
        .map(|text| ("message.txt", text))
        .or_else(|| message.body_html(0).map(|html| ("message.html", html)))
    {
        entries.push(name, body.into_owned().into_bytes());
    }
    message.attachments().enumerate().for_each(|(index, part)| {
        entries.push(
            part.attachment_name()
                .map_or_else(|| format!("attachment-{index}"), str::to_owned),
            part.decoded().into_owned(),
        );
    });
    Ok(entries)
}
