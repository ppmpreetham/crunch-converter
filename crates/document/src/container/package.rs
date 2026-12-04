use std::io::{Cursor, Read, Write};

use crunch_core::BoxError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::config::{MAX_PARTS, MIMETYPE};

pub struct Package<'a>(ZipArchive<Cursor<&'a [u8]>>);

impl<'a> Package<'a> {
    pub fn open(input: &'a [u8]) -> Result<Self, BoxError> {
        Ok(Self(ZipArchive::new(Cursor::new(input))?))
    }

    pub fn text(&mut self, name: &str) -> Result<String, BoxError> {
        let mut text = String::new();
        self.0.by_name(name)?.read_to_string(&mut text)?;
        Ok(text)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.file_names()
    }

    pub fn numbered(
        &mut self,
        first: usize,
        name: impl Fn(usize) -> String,
    ) -> impl Iterator<Item = (usize, String)> {
        (first..first + MAX_PARTS)
            .map_while(move |index| self.text(&name(index)).ok().map(|text| (index, text)))
    }
}

pub fn pack<'a>(
    entries: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Result<Vec<u8>, BoxError> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    entries
        .into_iter()
        .try_for_each(|(name, data)| -> Result<(), BoxError> {
            let method = if name == MIMETYPE {
                CompressionMethod::Stored
            } else {
                CompressionMethod::Deflated
            };
            writer.start_file(
                name,
                SimpleFileOptions::default().compression_method(method),
            )?;
            Ok(writer.write_all(data)?)
        })?;
    Ok(writer.finish()?.into_inner())
}
