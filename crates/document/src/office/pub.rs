use std::collections::HashSet;

use crunch_core::BoxError;

use super::compound::{stream, u16_at, u32_at, utf16};
use crate::config::MAX_PARTS;
use crate::markdown::{Kind, push_block};

const CONTENTS: &str = "Quill/QuillSub/CONTENTS";
const FIRST_LIST: usize = 0x18;
const END_OF_LISTS: usize = 0xffff_ffff;
const LIST_COUNT: usize = 2;
const LIST_NEXT: usize = 4;
const LIST_ENTRIES: usize = 8;
const ENTRY_SIZE: usize = 24;
const ENTRY_NAME: usize = 2;
const ENTRY_OFFSET: usize = 16;
const ENTRY_LENGTH: usize = 20;
const TEXT: &[u8] = b"TEXT";
const STRINGS: &[u8] = b"STRS";
const PARAGRAPH_END: char = '\r';
const LINE_BREAK: char = '\u{b}';

struct Chunk<'a> {
    name: &'a [u8],
    offset: usize,
    length: usize,
}

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let contents = stream(input, CONTENTS)?;
    let chunks = chunks(&contents)?;
    let text = chunks
        .iter()
        .find(|chunk| chunk.name == TEXT)
        .ok_or("the publication has no text chunk")?;
    let body = contents
        .get(text.offset..text.offset + text.length)
        .ok_or("the text chunk is truncated")?;
    let lengths = chunks
        .iter()
        .find(|chunk| chunk.name == STRINGS)
        .map(|chunk| story_lengths(&contents, chunk.offset))
        .transpose()?
        .unwrap_or_else(|| vec![body.len() / 2]);
    let mut markdown = String::new();
    lengths.iter().try_fold(0, |start, &units| {
        let end = start + units * 2;
        push_story(
            &mut markdown,
            body.get(start..end).ok_or("a story is truncated")?,
        );
        Ok::<usize, BoxError>(end)
    })?;
    Ok(markdown)
}

fn chunks(contents: &[u8]) -> Result<Vec<Chunk<'_>>, BoxError> {
    let mut chunks = Vec::new();
    let mut seen = HashSet::new();
    let mut list = FIRST_LIST;
    while list != END_OF_LISTS && seen.insert(list) && seen.len() <= MAX_PARTS {
        let count = usize::from(u16_at(contents, list + LIST_COUNT)?);
        (0..count).try_for_each(|index| {
            let entry = list + LIST_ENTRIES + index * ENTRY_SIZE;
            chunks.push(Chunk {
                name: contents
                    .get(entry + ENTRY_NAME..entry + ENTRY_NAME + 4)
                    .ok_or("a chunk reference is truncated")?,
                offset: u32_at(contents, entry + ENTRY_OFFSET)?,
                length: u32_at(contents, entry + ENTRY_LENGTH)?,
            });
            Ok::<(), BoxError>(())
        })?;
        list = u32_at(contents, list + LIST_NEXT)?;
    }
    Ok(chunks)
}

fn story_lengths(contents: &[u8], offset: usize) -> Result<Vec<usize>, BoxError> {
    let count = u32_at(contents, offset)?.min(MAX_PARTS);
    let start = offset + 4 + u32_at(contents, offset + 4)?;
    (0..count)
        .map(|index| u32_at(contents, start + 4 * index))
        .collect()
}

fn push_story(markdown: &mut String, bytes: &[u8]) {
    utf16(bytes)
        .split(PARAGRAPH_END)
        .map(|paragraph| {
            paragraph
                .chars()
                .filter_map(|character| match character {
                    LINE_BREAK => Some('\n'),
                    '\t' => Some('\t'),
                    other if other.is_control() => None,
                    other => Some(other),
                })
                .collect::<String>()
        })
        .for_each(|paragraph| push_block(markdown, Kind::Paragraph, &paragraph));
}
