use std::io::{Cursor, Read};

use crunch_core::BoxError;
use zip::ZipArchive;

use crate::config::MAX_ENTRY_SIZE;

pub struct Archive<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
}

fn normalize(name: &str) -> String {
    name.replace('\\', "/")
        .trim_start_matches('/')
        .replace("%20", " ")
        .to_ascii_lowercase()
}

pub fn resolve(base: &str, target: &str) -> String {
    let target = target.replace('\\', "/");
    if target.starts_with('/') {
        return target.trim_start_matches('/').to_owned();
    }
    let base = base.replace('\\', "/");
    let directory = base.rsplit_once('/').map_or("", |(directory, _)| directory);
    let mut parts: Vec<&str> = directory
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    for part in target.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

impl<'a> Archive<'a> {
    pub fn open(input: &'a [u8]) -> Result<Self, BoxError> {
        Ok(Self {
            zip: ZipArchive::new(Cursor::new(input))?,
        })
    }

    pub fn names(&self) -> Vec<String> {
        self.zip.file_names().map(str::to_owned).collect()
    }

    fn index(&self, name: &str) -> Option<usize> {
        let wanted = normalize(name);
        self.zip
            .file_names()
            .find(|candidate| normalize(candidate) == wanted)
            .and_then(|found| self.zip.index_for_name(found))
    }

    pub fn contains(&self, name: &str) -> bool {
        self.index(name).is_some()
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, BoxError> {
        let index = self
            .index(name)
            .ok_or_else(|| format!("the package has no part named {name}"))?;
        let entry = self.zip.by_index(index)?;
        let mut bytes = Vec::new();
        entry.take(MAX_ENTRY_SIZE).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    pub fn read_text(&mut self, name: &str) -> Result<String, BoxError> {
        let bytes = self.read(name)?;
        Ok(match bytes.as_slice() {
            [0xFF, 0xFE, rest @ ..] => char::decode_utf16(
                rest.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]])),
            )
            .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect(),
            [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
            other => String::from_utf8_lossy(other).into_owned(),
        })
    }
}
