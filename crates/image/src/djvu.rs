mod bzz;
mod iff;
mod iw44;
mod jb2;
mod page;
mod zp;

use crunch_core::BoxError;
use image::DynamicImage;

use bzz::decompress;
use iff::{FormKind, Kind, chunks, form};
use page::render;

const MAGIC: &[u8; 4] = b"AT&T";
const BUNDLED: u8 = 0x80;
const VERSION_MASK: u8 = 0x7f;
const HAS_NAME: u8 = 0x80;
const HAS_TITLE: u8 = 0x40;
const TYPE_MASK: u8 = 0x3f;
const PAGE_TYPE: u8 = 1;
const OLD_PAGE: u8 = 1;
const OLD_NAME: u8 = 2;
const OLD_TITLE: u8 = 4;
const OFFSET_SIZE: usize = 4;
const OLD_ENTRY_SIZE: usize = 7;
const SIZE_FIELD: usize = 3;

enum Document<'a> {
    Single(&'a [u8]),
    Bundle(Bundle<'a>),
}

struct Bundle<'a> {
    input: &'a [u8],
    ids: Vec<Vec<u8>>,
    offsets: Vec<usize>,
    pages: Vec<usize>,
}

pub fn first_page(input: &[u8]) -> Result<DynamicImage, BoxError> {
    pages(input)?
        .next()
        .ok_or("the djvu document has no pages")?
}

pub fn pages(
    input: &[u8],
) -> Result<impl Iterator<Item = Result<DynamicImage, BoxError>> + '_, BoxError> {
    let document = Document::parse(input)?;
    let count = match &document {
        Document::Single(_) => 1,
        Document::Bundle(bundle) => bundle.page_count(),
    };
    Ok((0..count).map(move |index| match &document {
        Document::Single(body) => render(body, None),
        Document::Bundle(bundle) => bundle.page(index),
    }))
}

impl<'a> Document<'a> {
    fn parse(input: &'a [u8]) -> Result<Self, BoxError> {
        let data = input.strip_prefix(MAGIC).unwrap_or(input);
        let (kind, body) = form(data)?;
        match kind {
            FormKind::Page => Ok(Self::Single(body)),
            FormKind::Document => Bundle::parse(input, body).map(Self::Bundle),
            FormKind::Shared | FormKind::Other => {
                Err("the file is not a djvu page or document".into())
            }
        }
    }
}

impl<'a> Bundle<'a> {
    fn parse(input: &'a [u8], body: &'a [u8]) -> Result<Self, BoxError> {
        let chunks = chunks(body)?;
        let directory = chunks
            .iter()
            .find(|chunk| chunk.kind == Kind::Directory)
            .ok_or("the djvu document has no directory")?;
        let (&[flags, high, low], rest) = directory
            .data
            .split_first_chunk::<3>()
            .ok_or("the djvu directory is truncated")?;
        if flags & BUNDLED == 0 {
            return Err("indirect djvu documents are not supported".into());
        }
        let version = flags & VERSION_MASK;
        let count = usize::from(u16::from_be_bytes([high, low]));
        let entry = if version == 0 {
            OLD_ENTRY_SIZE
        } else {
            OFFSET_SIZE
        };
        let table = rest
            .get(..count * entry)
            .ok_or("the djvu directory is truncated")?;
        let offsets = table
            .chunks_exact(entry)
            .map(|entry| {
                let bytes = entry
                    .first_chunk::<4>()
                    .ok_or("the djvu directory is truncated")?;
                Ok(usize::try_from(u32::from_be_bytes(*bytes))?)
            })
            .collect::<Result<Vec<_>, BoxError>>()?;
        let meta = decompress(rest.get(count * entry..).unwrap_or_default())?;
        let skip = if version == 0 { 0 } else { count * SIZE_FIELD };
        let flags = meta
            .get(skip..skip + count)
            .ok_or("the djvu directory is truncated")?;
        let (ids, pages) = names(meta.get(skip + count..).unwrap_or_default(), flags, version)?;
        Ok(Self {
            input,
            ids,
            offsets,
            pages,
        })
    }

    fn page_count(&self) -> usize {
        self.pages.len()
    }

    fn page(&self, index: usize) -> Result<DynamicImage, BoxError> {
        let component = *self.pages.get(index).ok_or("the djvu page is missing")?;
        let (_, body) = self.component(component)?;
        let shared = chunks(body)?
            .iter()
            .filter(|chunk| chunk.kind == Kind::Include)
            .find_map(|chunk| self.dictionary(chunk.data));
        render(body, shared)
    }

    fn component(&self, index: usize) -> Result<(FormKind, &'a [u8]), BoxError> {
        let offset = *self
            .offsets
            .get(index)
            .ok_or("the djvu component is missing")?;
        form(
            self.input
                .get(offset..)
                .ok_or("the djvu component offset is out of range")?,
        )
    }

    fn dictionary(&self, id: &[u8]) -> Option<&'a [u8]> {
        let id = id.trim_ascii();
        let index = self
            .ids
            .iter()
            .position(|candidate| candidate.as_slice() == id)?;
        let (_, body) = self.component(index).ok()?;
        chunks(body)
            .ok()?
            .into_iter()
            .find(|chunk| chunk.kind == Kind::Dictionary)
            .map(|chunk| chunk.data)
    }
}

fn names(
    strings: &[u8],
    flags: &[u8],
    version: u8,
) -> Result<(Vec<Vec<u8>>, Vec<usize>), BoxError> {
    let mut parts = strings.split(|byte| *byte == 0);
    let mut ids = Vec::with_capacity(flags.len());
    let mut pages = Vec::new();
    for (index, &flag) in flags.iter().enumerate() {
        let (page, named, titled) = if version == 0 {
            (
                flag & OLD_PAGE != 0,
                flag & OLD_NAME != 0,
                flag & OLD_TITLE != 0,
            )
        } else {
            (
                flag & TYPE_MASK == PAGE_TYPE,
                flag & HAS_NAME != 0,
                flag & HAS_TITLE != 0,
            )
        };
        ids.push(
            parts
                .next()
                .ok_or("the djvu directory names are truncated")?
                .to_vec(),
        );
        if named {
            parts.next();
        }
        if titled {
            parts.next();
        }
        if page {
            pages.push(index);
        }
    }
    Ok((ids, pages))
}
