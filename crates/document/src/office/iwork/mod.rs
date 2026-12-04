mod keynote;
mod legacy;
mod pages;

use std::io::{Cursor, Read};

use crunch_core::BoxError;
use crunch_iwork::{Archive, Role};
use flate2::read::GzDecoder;
use zip::ZipArchive;

use crate::config::MAX_EBOOK_BYTES;
use crate::markdown::{Kind, push_block};

const STORAGE: u32 = 2001;

pub use keynote::read as read_keynote;
pub use pages::read as read_pages;

fn legacy_xml(input: &[u8], name: &str) -> Result<Option<String>, BoxError> {
    let Ok(mut zip) = ZipArchive::new(Cursor::new(input)) else {
        return Ok(None);
    };
    let compressed = format!("{name}.gz");
    let (index, gzipped) = match (zip.index_for_name(name), zip.index_for_name(&compressed)) {
        (Some(index), _) => (index, false),
        (None, Some(index)) => (index, true),
        (None, None) => return Ok(None),
    };
    let limit = u64::try_from(MAX_EBOOK_BYTES)?;
    let entry = zip.by_index(index)?;
    let mut xml = String::new();
    if gzipped {
        GzDecoder::new(entry).take(limit).read_to_string(&mut xml)?;
    } else {
        entry.take(limit).read_to_string(&mut xml)?;
    }
    Ok(Some(xml))
}

fn push_storage(archive: &Archive, storage: u64, headings: bool, markdown: &mut String) {
    if archive.kind(storage) != Some(STORAGE) {
        return;
    }
    for (role, text) in crunch_iwork::paragraphs(archive, storage) {
        let kind = if headings {
            kind(role)
        } else {
            Kind::Paragraph
        };
        push_block(markdown, kind, &text);
    }
}

fn kind(role: Role) -> Kind {
    match role {
        Role::Paragraph => Kind::Paragraph,
        Role::Heading(level) => Kind::Heading(level),
    }
}
