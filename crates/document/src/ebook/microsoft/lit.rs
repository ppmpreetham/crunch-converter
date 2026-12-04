use std::borrow::Cow;

use crunch_core::BoxError;

use super::directory::Directory;
use super::unbinary::{self, next_char};
use super::{des, mssha1};
use crate::config::MAX_EBOOK_BYTES;
use crate::ebook::binary::{byte, le16, le32, slice, tail, within};
use crate::ebook::codec::lzx;
use crate::markup::{self, Markup};

const MAGIC: &[u8] = b"ITOLITLS";
const PIECE_SIZE: usize = 16;
const BLOCK_SIZE: usize = 48;
const CAOL: &[u8] = b"CAOL";
const ITSF: &[u8] = b"ITSF";
const IFCM: &[u8] = b"IFCM";
const AOLL: &[u8] = b"AOLL";
const CHUNK_HEADER: usize = 48;
const NAME_LIST: &str = "::DataSpace/NameList";
const STORAGE: &str = "::DataSpace/Storage/";
const MANIFEST: &str = "/manifest";
const META: &str = "/meta";
const DRM_SOURCE: &str = "/DRMStorage/DRMSource";
const DRM_SEALED: &str = "/DRMStorage/DRMSealed";
const DRM_BOOKPLATE: &str = "/DRMStorage/DRMBookplate";
const DRM_LICENSE: &str = "/DRMStorage/Licenses/EUL";
const DES_GUID: [u8; 16] = *b"\xa2\xe4\xf6\x67\xbf\x60\xd3\x11\x85\x40\x00\xc0\x4f\x58\xc3\xcf";
const LZX_GUID: [u8; 16] = *b"\xc6\x07\x90\x0a\x76\x40\xd3\x11\x87\x89\x00\x00\xf8\x10\x57\x54";
const LZX_RESET_TABLE: &str =
    "/Transform/{0A9007C6-4076-11D3-8789-0000F8105754}/InstanceData/ResetTable";
const MANIFEST_STATES: usize = 4;
const HASH_BLOCK: usize = 64;
const HASH_PREFIX: usize = 2;
const KEY_SIZE: usize = 8;
const CONTROL_SIGNATURE: &[u8] = b"LZXC";
const CONTROL_WINDOW: usize = 12;
const RESET_HEADER: usize = 12;
const RESET_LENGTH: usize = 16;
const RESET_INTERVAL: usize = 32;
const RESET_ENTRY: usize = 8;
const MIN_WINDOW_BITS: u32 = 14;

struct Book<'a> {
    input: &'a [u8],
    content: usize,
    directory: Directory,
    sections: Vec<Result<Vec<u8>, String>>,
}

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let book = Book::open(input)?;
    spine(&book.file(MANIFEST)?)?
        .iter()
        .try_fold(String::new(), |mut markdown, item| {
            let content = book.file(&format!("/data/{item}/content"))?;
            let atoms = book
                .file(&format!("/data/{item}/atom"))
                .map_or_else(|_| Ok(Vec::new()), |atoms| tag_atoms(&atoms))?;
            markdown.push_str(&markup::read(
                &unbinary::to_html(&content, &atoms)?,
                Markup::Html,
            )?);
            markdown.push_str("\n\n");
            Ok(markdown)
        })
}

impl<'a> Book<'a> {
    fn open(input: &'a [u8]) -> Result<Self, BoxError> {
        if !input.starts_with(MAGIC) || le32(input, 8)? != 1 {
            return Err("the file has no LIT header".into());
        }
        let (header_size, pieces) = (
            within(input, le32(input, 12)?)?,
            le32(input, 16)?.min(input.len() / PIECE_SIZE),
        );
        let secondary = slice(input, header_size + pieces * PIECE_SIZE, le32(input, 20)?)?;
        let directory_piece = slice(input, header_size + PIECE_SIZE, PIECE_SIZE)?;
        let mut book = Self {
            input,
            content: within(input, content_offset(secondary)?)?,
            directory: directory(slice(
                input,
                le32(directory_piece, 0)?,
                le32(directory_piece, 8)?,
            )?)?,
            sections: Vec::new(),
        };
        if book.directory.find(DRM_LICENSE).is_some() {
            return Err("this LIT book is DRM protected".into());
        }
        let key = book.book_key().ok();
        book.sections = section_names(&book.file(NAME_LIST)?)?
            .iter()
            .enumerate()
            .map(|(index, name)| match index {
                0 => Ok(Vec::new()),
                _ => book.section(name, key).map_err(|error| error.to_string()),
            })
            .collect();
        Ok(book)
    }

    fn file(&self, name: &str) -> Result<Cow<'a, [u8]>, BoxError> {
        let (section, span) = self
            .directory
            .find(name)
            .ok_or_else(|| format!("the LIT book has no {name}"))?;
        if section == 0 {
            let start = self
                .content
                .checked_add(span.start)
                .ok_or("the LIT file is out of bounds")?;
            return Ok(Cow::Borrowed(slice(self.input, start, span.len())?));
        }
        let data = self
            .sections
            .get(section)
            .ok_or("the LIT section does not exist")?
            .as_ref()
            .map_err(|error| BoxError::from(error.as_str()))?;
        Ok(Cow::Owned(
            data.get(span)
                .ok_or("the LIT file is out of bounds")?
                .to_vec(),
        ))
    }

    fn stored(&self, name: &str) -> Result<Cow<'a, [u8]>, BoxError> {
        match self.directory.find(name) {
            Some((0, _)) => self.file(name),
            _ => Err(format!("the LIT book has no stored {name}").into()),
        }
    }

    fn book_key(&self) -> Result<[u8; KEY_SIZE], BoxError> {
        let mut files = vec![self.stored(META)?, self.stored(DRM_SOURCE)?];
        if self.directory.find(DRM_BOOKPLATE).is_some() {
            files.push(self.stored(DRM_BOOKPLATE)?);
        }
        let mut data = vec![0; HASH_PREFIX];
        for file in &files {
            data.extend_from_slice(file);
            data.resize(data.len().next_multiple_of(HASH_BLOCK), 0);
        }
        let mut key = [0; KEY_SIZE];
        mssha1::digest(&data)
            .iter()
            .enumerate()
            .for_each(|(index, byte)| key[index % KEY_SIZE] ^= byte);
        let sealed = des::decrypt(key, &self.stored(DRM_SEALED)?);
        match sealed.split_first() {
            Some((0, rest)) => Ok(slice(rest, 0, KEY_SIZE)?.try_into()?),
            _ => Err("the LIT title key cannot be decrypted".into()),
        }
    }

    fn section(&self, name: &str, key: Option<[u8; KEY_SIZE]>) -> Result<Vec<u8>, BoxError> {
        let path = format!("{STORAGE}{name}");
        let mut transforms = self.stored(&format!("{path}/Transform/List"))?.into_owned();
        let mut content = self.stored(&format!("{path}/Content"))?.into_owned();
        let control = self.stored(&format!("{path}/ControlData"))?;
        let mut control = control.as_ref();
        while !content.is_empty()
            && let Some((guid, rest)) = transforms.split_first_chunk::<16>()
        {
            let size = (le32(control, 0)? + 1) * 4;
            content = match *guid {
                DES_GUID => des::decrypt(key.ok_or("this LIT book is DRM protected")?, &content),
                LZX_GUID => {
                    let table = self.stored(&format!("{path}{LZX_RESET_TABLE}"))?;
                    decompress(&content, control, &table)?
                }
                _ => return Err("the LIT book uses an unknown transform".into()),
            };
            control = tail(control, size)?;
            transforms = rest.to_vec();
        }
        Ok(content)
    }
}

fn content_offset(secondary: &[u8]) -> Result<usize, BoxError> {
    let mut offset = le32(secondary, 4)?;
    while let Ok(block) = slice(secondary, offset, 4) {
        match block {
            ITSF => return le32(secondary, offset + 16),
            CAOL => offset += BLOCK_SIZE,
            _ => break,
        }
    }
    Err("the LIT book has no content offset".into())
}

fn directory(piece: &[u8]) -> Result<Directory, BoxError> {
    if !piece.starts_with(IFCM) {
        return Err("the LIT directory is invalid".into());
    }
    let chunk_size = le32(piece, 8)?;
    let mut directory = Directory::default();
    tail(piece, 32)?
        .chunks_exact(chunk_size.max(CHUNK_HEADER + 2))
        .filter(|chunk| chunk.starts_with(AOLL))
        .try_for_each(|chunk| {
            let free = le32(chunk, 4)?;
            let available = chunk
                .len()
                .saturating_sub(free.saturating_add(CHUNK_HEADER));
            let count = match le16(chunk, chunk.len() - 2)? {
                0 => usize::from(u16::MAX),
                count => count,
            };
            directory.parse(slice(chunk, CHUNK_HEADER, available)?, count)
        })?;
    Ok(directory)
}

fn section_names(list: &[u8]) -> Result<Vec<String>, BoxError> {
    let mut position = 4;
    (0..le16(list, 2)?).try_fold(Vec::new(), |mut names, _| {
        let size = le16(list, position)? * 2 + 2;
        let units: Vec<u16> = slice(list, position + 2, size)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|&unit| unit != 0)
            .collect();
        names.push(String::from_utf16_lossy(&units));
        position += 2 + size;
        Ok(names)
    })
}

fn decompress(content: &[u8], control: &[u8], table: &[u8]) -> Result<Vec<u8>, BoxError> {
    if slice(control, 4, 4)? != CONTROL_SIGNATURE {
        return Err("the LIT compression control data is invalid".into());
    }
    let bits = usize::try_from(
        MIN_WINDOW_BITS + usize::BITS - le32(control, CONTROL_WINDOW)?.leading_zeros(),
    )?;
    let window = 1 << bits;
    let interval = le32(table, RESET_INTERVAL)?;
    let mut remaining = le32(table, RESET_LENGTH)?;
    if remaining > MAX_EBOOK_BYTES {
        return Err("the LIT section is too large".into());
    }
    let (mut output, mut accumulated, mut base) = (Vec::new(), interval, 0);
    let mut entry = le32(table, RESET_HEADER)? + RESET_ENTRY;
    while entry < table.len() && remaining >= window {
        if accumulated >= window {
            accumulated = 0;
            let end = le32(table, entry)?;
            output.extend(lzx::decompress(
                content
                    .get(base..end)
                    .ok_or("the LIT reset table is invalid")?,
                bits,
                None,
                window,
            )?);
            remaining -= window;
            base = end;
        }
        accumulated += interval;
        entry += RESET_ENTRY;
    }
    if remaining > 0 {
        output.extend(lzx::decompress(
            tail(content, base)?,
            bits,
            None,
            remaining,
        )?);
    }
    Ok(output)
}

fn spine(manifest: &[u8]) -> Result<Vec<String>, BoxError> {
    let mut position = 0;
    let mut spine = Vec::new();
    while let Ok(length) = byte(manifest, position)
        && length > 0
    {
        position += 1 + usize::from(length);
        spine.extend(manifest_group(manifest, &mut position)?);
        (1..MANIFEST_STATES).try_for_each(|_| manifest_group(manifest, &mut position).map(drop))?;
    }
    Ok(spine)
}

fn manifest_group(manifest: &[u8], position: &mut usize) -> Result<Vec<String>, BoxError> {
    let count = le32(manifest, *position)?.min(manifest.len());
    *position += 4;
    (0..count).try_fold(Vec::new(), |mut items, _| {
        *position += 4;
        items.push(sized_string(manifest, position)?);
        sized_string(manifest, position)?;
        sized_string(manifest, position)?;
        if manifest.get(*position) == Some(&0) {
            *position += 1;
        }
        Ok(items)
    })
}

fn sized_string(bytes: &[u8], position: &mut usize) -> Result<String, BoxError> {
    let length = next_char(bytes, position)?;
    (0..length).try_fold(String::new(), |mut text, _| {
        text.push(
            char::from_u32(next_char(bytes, position)?).unwrap_or(char::REPLACEMENT_CHARACTER),
        );
        Ok(text)
    })
}

fn tag_atoms(atoms: &[u8]) -> Result<Vec<String>, BoxError> {
    let mut position = 4;
    (0..le32(atoms, 0)?.min(atoms.len())).try_fold(Vec::new(), |mut tags, _| {
        let size = usize::from(byte(atoms, position)?);
        tags.push(String::from_utf8_lossy(slice(atoms, position + 1, size)?).into_owned());
        position += 1 + size;
        Ok(tags)
    })
}
