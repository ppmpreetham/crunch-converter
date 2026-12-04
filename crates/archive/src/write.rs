use std::io::{Cursor, Write};

use cpio::newc;
use crunch_core::{BoxError, Format};
use sevenz_rust2::{ArchiveEntry, ArchiveWriter};
use tar::{Builder, Header};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::codec::{Codec, compress};
use super::config::FILE_MODE;
use super::entries::Entries;

#[derive(Clone, Copy)]
pub enum Sink {
    Zip,
    Tar(Option<Codec>),
    Stream(Codec),
    SevenZip,
    TarInSevenZip,
    Cpio,
}

pub fn sink(format: Format) -> Option<Sink> {
    match format {
        Format::Zip | Format::Cbz => Some(Sink::Zip),
        Format::Tar => Some(Sink::Tar(None)),
        Format::TarGz => Some(Sink::Tar(Some(Codec::Gzip))),
        Format::TarBzip2 => Some(Sink::Tar(Some(Codec::Bzip2))),
        Format::TarXz => Some(Sink::Tar(Some(Codec::Xz))),
        Format::TarZstd => Some(Sink::Tar(Some(Codec::Zstd))),
        Format::Gz => Some(Sink::Stream(Codec::Gzip)),
        Format::Bzip2 => Some(Sink::Stream(Codec::Bzip2)),
        Format::Xz => Some(Sink::Stream(Codec::Xz)),
        Format::Lzma => Some(Sink::Stream(Codec::Lzma)),
        Format::Lz => Some(Sink::Stream(Codec::Lzip)),
        Format::Zstd => Some(Sink::Stream(Codec::Zstd)),
        Format::SevenZip => Some(Sink::SevenZip),
        Format::TarSevenZip => Some(Sink::TarInSevenZip),
        Format::Cpio => Some(Sink::Cpio),
        _ => None,
    }
}

pub fn write(entries: &Entries, sink: Sink) -> Result<Vec<u8>, BoxError> {
    match sink {
        Sink::Zip => zip(entries),
        Sink::Tar(None) => tar(entries),
        Sink::Tar(Some(codec)) => compress(codec, &tar(entries)?),
        Sink::Stream(codec) => compress(codec, entries.single()?),
        Sink::SevenZip => seven_zip(entries.iter()),
        Sink::TarInSevenZip => seven_zip([("archive.tar", tar(entries)?.as_slice())]),
        Sink::Cpio => cpio(entries),
    }
}

fn zip(entries: &Entries) -> Result<Vec<u8>, BoxError> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    entries
        .iter()
        .try_for_each(|(name, content)| -> Result<(), BoxError> {
            writer.start_file(name, SimpleFileOptions::default())?;
            Ok(writer.write_all(content)?)
        })?;
    Ok(writer.finish()?.into_inner())
}

fn tar(entries: &Entries) -> Result<Vec<u8>, BoxError> {
    let mut builder = Builder::new(Vec::new());
    entries.iter().try_for_each(|(name, content)| {
        let mut header = Header::new_gnu();
        header.set_size(u64::try_from(content.len()).unwrap_or(u64::MAX));
        header.set_mode(FILE_MODE);
        header.set_cksum();
        builder.append_data(&mut header, name, content)
    })?;
    Ok(builder.into_inner()?)
}

fn seven_zip<'a>(
    entries: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Result<Vec<u8>, BoxError> {
    let mut writer = ArchiveWriter::new(Cursor::new(Vec::new()))?;
    entries.into_iter().try_for_each(|(name, content)| {
        writer
            .push_archive_entry(ArchiveEntry::new_file(name), Some(content))
            .map(|_| ())
    })?;
    Ok(writer.finish()?.into_inner())
}

fn cpio(entries: &Entries) -> Result<Vec<u8>, BoxError> {
    let output = entries.iter().try_fold(
        Vec::new(),
        |output, (name, content)| -> Result<Vec<u8>, BoxError> {
            let mut writer = newc::Builder::new(name)
                .mode(FILE_MODE)
                .write(output, u32::try_from(content.len())?);
            writer.write_all(content)?;
            Ok(writer.finish()?)
        },
    )?;
    Ok(newc::trailer(output)?)
}
