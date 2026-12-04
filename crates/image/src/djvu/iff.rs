use crunch_core::BoxError;

use crate::config::MAX_DJVU_CHUNKS;

const HEADER: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Form,
    Directory,
    Info,
    Include,
    Dictionary,
    Mask,
    Background,
    Foreground,
    Palette,
    BackgroundJpeg,
    ForegroundJpeg,
    Other,
}

impl From<[u8; 4]> for Kind {
    fn from(id: [u8; 4]) -> Self {
        match &id {
            b"FORM" => Self::Form,
            b"DIRM" => Self::Directory,
            b"INFO" => Self::Info,
            b"INCL" => Self::Include,
            b"Djbz" => Self::Dictionary,
            b"Sjbz" => Self::Mask,
            b"BG44" => Self::Background,
            b"FG44" => Self::Foreground,
            b"FGbz" => Self::Palette,
            b"BGjp" => Self::BackgroundJpeg,
            b"FGjp" => Self::ForegroundJpeg,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FormKind {
    Page,
    Document,
    Shared,
    Other,
}

impl From<[u8; 4]> for FormKind {
    fn from(id: [u8; 4]) -> Self {
        match &id {
            b"DJVU" => Self::Page,
            b"DJVM" => Self::Document,
            b"DJVI" => Self::Shared,
            _ => Self::Other,
        }
    }
}

pub struct Chunk<'a> {
    pub kind: Kind,
    pub data: &'a [u8],
}

pub fn form(input: &[u8]) -> Result<(FormKind, &[u8]), BoxError> {
    let (&id, rest) = input
        .split_first_chunk::<4>()
        .ok_or("the iff form is truncated")?;
    let (&length, rest) = rest
        .split_first_chunk::<4>()
        .ok_or("the iff form is truncated")?;
    if Kind::from(id) != Kind::Form {
        return Err("the iff data does not start with a form".into());
    }
    let length = usize::try_from(u32::from_be_bytes(length))?;
    let body = rest.get(..length).ok_or("the iff form is truncated")?;
    let (&kind, body) = body
        .split_first_chunk::<4>()
        .ok_or("the iff form is truncated")?;
    Ok((FormKind::from(kind), body))
}

pub fn chunks(body: &[u8]) -> Result<Vec<Chunk<'_>>, BoxError> {
    let mut chunks = Vec::new();
    let mut position = 0;
    while position + HEADER <= body.len() {
        if chunks.len() >= MAX_DJVU_CHUNKS {
            return Err("the iff form has too many chunks".into());
        }
        let header = body
            .get(position..position + HEADER)
            .ok_or("the iff chunk is truncated")?;
        let (&id, length) = header
            .split_first_chunk::<4>()
            .ok_or("the iff chunk is truncated")?;
        let length = usize::try_from(u32::from_be_bytes(length.try_into()?))?;
        let start = position + HEADER;
        let data = body
            .get(start..start + length)
            .ok_or("the iff chunk is truncated")?;
        let kind = Kind::from(id);
        let whole = if kind == Kind::Form {
            body.get(position..start + length)
                .ok_or("the iff chunk is truncated")?
        } else {
            data
        };
        chunks.push(Chunk { kind, data: whole });
        position = start + length + (length & 1);
    }
    Ok(chunks)
}
