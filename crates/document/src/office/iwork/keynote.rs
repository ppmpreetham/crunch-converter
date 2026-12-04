use std::collections::HashSet;
use std::fmt::Write;

use crunch_core::BoxError;
use crunch_iwork::Archive;

use super::legacy::{self, Layout};
use super::{legacy_xml, push_storage};
use crate::config::{MAX_EBOOK_DEPTH, MAX_PARTS};

const LEGACY_INDEX: &str = "index.apxl";
const DOCUMENT: u32 = 1;
const DOCUMENT_SHOW: u32 = 2;
const SHOW_TREE: u32 = 3;
const TREE_NODES: u32 = 2;
const NODE_CHILDREN: u32 = 1;
const NODE_SLIDE: u32 = 2;
const SLIDE_DRAWABLES: u32 = 7;
const PLACEHOLDER: u32 = 7;
const SHAPE: u32 = 2011;
const SHAPE_SUPER: u32 = 1;
const SHAPE_STORAGE: u32 = 2;

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    if let Some(xml) = legacy_xml(input, LEGACY_INDEX)? {
        return legacy::read(&xml, Layout::Keynote);
    }
    let archive = Archive::open(input)?;
    let tree = archive
        .of_kind(DOCUMENT)
        .find_map(|document| archive.message(archive.message(document)?.reference(DOCUMENT_SHOW)?))
        .and_then(|show| show.message(SHOW_TREE))
        .ok_or("the Keynote document has no slides")?;
    let mut slides = Vec::new();
    let mut seen = HashSet::new();
    tree.references(TREE_NODES)
        .for_each(|node| collect(&archive, node, 0, &mut seen, &mut slides));
    let mut markdown = String::new();
    for (index, slide) in slides.into_iter().enumerate() {
        write!(markdown, "## Slide {}\n\n", index + 1)?;
        archive
            .message(slide)
            .into_iter()
            .flat_map(|message| message.references(SLIDE_DRAWABLES).collect::<Vec<_>>())
            .filter_map(|drawable| storage(&archive, drawable))
            .for_each(|storage| push_storage(&archive, storage, false, &mut markdown));
    }
    Ok(markdown)
}

fn collect(
    archive: &Archive,
    node: u64,
    depth: usize,
    seen: &mut HashSet<u64>,
    slides: &mut Vec<u64>,
) {
    if depth > MAX_EBOOK_DEPTH || seen.len() >= MAX_PARTS || !seen.insert(node) {
        return;
    }
    let Some(message) = archive.message(node) else {
        return;
    };
    slides.extend(message.reference(NODE_SLIDE));
    message
        .references(NODE_CHILDREN)
        .for_each(|child| collect(archive, child, depth + 1, seen, slides));
}

fn storage(archive: &Archive, drawable: u64) -> Option<u64> {
    let message = archive.message(drawable)?;
    match archive.kind(drawable)? {
        SHAPE => message.reference(SHAPE_STORAGE),
        PLACEHOLDER => message.message(SHAPE_SUPER)?.reference(SHAPE_STORAGE),
        _ => None,
    }
}
