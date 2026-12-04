use std::borrow::Cow;

use crunch_core::BoxError;

use super::directory::Directory;
use crate::ebook::binary::{le16, le32, le64, slice, within};
use crate::ebook::codec::{lzx, windows1252};
use crate::markup::{self, Markup};

const MAGIC: &[u8] = b"ITSF";
const DIRECTORY_OFFSET: usize = 0x48;
const CONTENT_OFFSET: usize = 0x58;
const MODERN_VERSION: usize = 3;
const ITSP_SIZE: usize = 0x54;
const CHUNK_SIZE: usize = 0x10;
const FIRST_LISTING: usize = 0x20;
const LAST_LISTING: usize = 0x24;
const CHUNK_COUNT: usize = 0x2c;
const MAX_CHUNK_SIZE: usize = 8192;
const LISTING: &[u8] = b"PMGL";
const LISTING_ENTRIES: usize = 0x14;
const CONTENT: &str = "::DataSpace/Storage/MSCompressed/Content";
const CONTROL: &str = "::DataSpace/Storage/MSCompressed/ControlData";
const SPAN_INFO: &str = "::DataSpace/Storage/MSCompressed/SpanInfo";
const RESET_TABLE: &str = "::DataSpace/Storage/MSCompressed/Transform/{7FC28940-9D31-11D0-9B27-00A0C91E9C7C}/InstanceData/ResetTable";
const CONTROL_SIGNATURE: &[u8] = b"LZXC";
const FRAME_SIZE: usize = 0x8000;
const RESET_LENGTH: usize = 0x10;
const TABLE_OF_CONTENTS: &str = ".hhc";
const TOPIC_EXTENSIONS: [&str; 2] = [".htm", ".html"];

struct Help<'a> {
    input: &'a [u8],
    directory: Directory,
    content: usize,
    compressed: Vec<u8>,
}

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let help = Help::open(input)?;
    help.topics()
        .iter()
        .try_fold(String::new(), |mut markdown, topic| {
            let html = windows1252::decode_guess(&help.file(topic)?);
            markdown.push_str(&markup::read(&html, Markup::Html)?);
            markdown.push_str("\n\n");
            Ok(markdown)
        })
}

impl<'a> Help<'a> {
    fn open(input: &'a [u8]) -> Result<Self, BoxError> {
        if !input.starts_with(MAGIC) {
            return Err("the file has no ITSF header".into());
        }
        let listing = within(input, le64(input, DIRECTORY_OFFSET)?)?;
        let chunk_size = le32(input, listing + CHUNK_SIZE)?;
        if !(LISTING_ENTRIES + 2..=MAX_CHUNK_SIZE).contains(&chunk_size) {
            return Err("the CHM directory chunk size is invalid".into());
        }
        let chunks = listing + ITSP_SIZE;
        let content = match le32(input, 4)? {
            version if version >= MODERN_VERSION => le64(input, CONTENT_OFFSET)?,
            _ => chunk_size
                .checked_mul(le32(input, listing + CHUNK_COUNT)?)
                .and_then(|size| size.checked_add(chunks))
                .ok_or("the CHM directory is too large")?,
        };
        let content = within(input, content)?;
        let mut directory = Directory::default();
        (le32(input, listing + FIRST_LISTING)?..=le32(input, listing + LAST_LISTING)?)
            .take(input.len() / chunk_size)
            .try_for_each(|index| {
                let start = index
                    .checked_mul(chunk_size)
                    .and_then(|start| start.checked_add(chunks))
                    .ok_or("the CHM directory is out of bounds")?;
                let chunk = slice(input, start, chunk_size)?;
                if !chunk.starts_with(LISTING) {
                    return Ok(());
                }
                let count = le16(chunk, chunk_size - 2)?;
                directory.parse(
                    slice(chunk, LISTING_ENTRIES, chunk_size - LISTING_ENTRIES - 2)?,
                    count,
                )
            })?;
        let mut help = Self {
            input,
            directory,
            content,
            compressed: Vec::new(),
        };
        if help.directory.find(CONTENT).is_some() {
            help.compressed = help.decompress()?;
        }
        Ok(help)
    }

    fn file(&self, name: &str) -> Result<Cow<'a, [u8]>, BoxError> {
        let (section, span) = self
            .directory
            .find(name)
            .ok_or_else(|| format!("the CHM file has no {name}"))?;
        match section {
            0 => Ok(Cow::Borrowed(slice(
                self.input,
                self.content
                    .checked_add(span.start)
                    .ok_or("the CHM file is out of bounds")?,
                span.len(),
            )?)),
            _ => Ok(Cow::Owned(
                self.compressed
                    .get(span)
                    .ok_or("the CHM topic is out of bounds")?
                    .to_vec(),
            )),
        }
    }

    fn decompress(&self) -> Result<Vec<u8>, BoxError> {
        let control = self.file(CONTROL)?;
        if slice(&control, 4, 4)? != CONTROL_SIGNATURE {
            return Err("the CHM compression control data is invalid".into());
        }
        let scale = match le32(&control, 8)? {
            1 => 1,
            2 => FRAME_SIZE,
            _ => return Err("the CHM compression control version is unknown".into()),
        };
        let (interval, window) = (le32(&control, 12)? * scale, le32(&control, 16)? * scale);
        if !window.is_power_of_two() || interval == 0 || interval % FRAME_SIZE != 0 {
            return Err("the CHM compression parameters are invalid".into());
        }
        let length = match self.file(RESET_TABLE) {
            Ok(table) => le64(&table, RESET_LENGTH)?,
            Err(_) => le64(&self.file(SPAN_INFO)?, 0)?,
        };
        let bits = usize::try_from(window.trailing_zeros())?;
        let mut data = lzx::decompress(
            &self.file(CONTENT)?,
            bits,
            Some(interval / FRAME_SIZE),
            length.next_multiple_of(FRAME_SIZE),
        )?;
        data.truncate(length);
        Ok(data)
    }

    fn topics(&self) -> Vec<String> {
        let mut topics: Vec<String> = Vec::new();
        self.directory
            .names()
            .filter(|name| name.to_ascii_lowercase().ends_with(TABLE_OF_CONTENTS))
            .filter_map(|name| self.file(name).ok())
            .flat_map(|hhc| locals(&windows1252::decode_guess(&hhc)))
            .filter_map(|local| self.resolve(&local))
            .for_each(|topic| {
                if !topics.contains(&topic) {
                    topics.push(topic);
                }
            });
        if topics.is_empty() {
            topics = self
                .directory
                .names()
                .filter(|name| is_topic(name))
                .map(str::to_owned)
                .collect();
        }
        topics
    }

    fn resolve(&self, local: &str) -> Option<String> {
        let path = local.rsplit_once("::").map_or(local, |(_, path)| path);
        let path = path
            .split('#')
            .next()
            .unwrap_or(path)
            .trim_start_matches('/');
        let name = format!("/{}", path.replace('\\', "/"));
        self.directory.find(&name).map(|_| name)
    }
}

fn is_topic(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with('/')
        && !lower.starts_with("/#")
        && !lower.starts_with("/$")
        && TOPIC_EXTENSIONS
            .iter()
            .any(|extension| lower.ends_with(extension))
}

fn locals(hhc: &str) -> Vec<String> {
    let lower = hhc.to_ascii_lowercase();
    lower
        .match_indices("<param")
        .filter_map(|(start, _)| {
            let end = start + lower.get(start..)?.find('>')?;
            let tag = (hhc.get(start..end)?, lower.get(start..end)?);
            (quoted(tag, "name=")?.eq_ignore_ascii_case("local"))
                .then(|| quoted(tag, "value="))
                .flatten()
                .map(str::to_owned)
        })
        .collect()
}

fn quoted<'t>((tag, lower): (&'t str, &str), key: &str) -> Option<&'t str> {
    let start = lower.find(key)? + key.len();
    let rest = tag.get(start..)?.trim_start();
    match rest.chars().next()? {
        quote @ ('"' | '\'') => rest.get(1..)?.split(quote).next(),
        _ => rest
            .split(|character: char| character.is_whitespace() || character == '>')
            .next(),
    }
}
