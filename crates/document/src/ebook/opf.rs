use std::collections::HashMap;

use crunch_core::BoxError;
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::container::{Package, attribute, attributes};
use crate::markup::{self, Markup};

pub fn read(package: &mut Package<'_>, root: &str) -> Result<String, BoxError> {
    let base = root.rsplit_once('/').map_or("", |(folder, _)| folder);
    let opf = package.text(root)?;
    let mut items = manifest(&opf)?;
    attributes(&opf, b"itemref", b"idref")?
        .iter()
        .filter_map(|id| items.remove(id))
        .try_fold(String::new(), |mut markdown, href| {
            markdown.push_str(&markup::read(
                &package.text(&resolve(base, &href))?,
                Markup::Html,
            )?);
            markdown.push_str("\n\n");
            Ok(markdown)
        })
}

fn manifest(opf: &str) -> Result<HashMap<String, String>, BoxError> {
    let mut reader = Reader::from_str(opf);
    let mut items = HashMap::new();
    loop {
        match reader.read_event()? {
            Event::Start(item) | Event::Empty(item) if item.local_name().as_ref() == b"item" => {
                if let (Some(id), Some(href)) = (attribute(&item, b"id"), attribute(&item, b"href"))
                {
                    items.insert(id, href);
                }
            }
            Event::Eof => return Ok(items),
            _ => {}
        }
    }
}

fn resolve(base: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or(href);
    let decoded = percent_decode(href);
    let mut segments: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
    decoded.split('/').for_each(|segment| match segment {
        "" | "." => {}
        ".." => {
            segments.pop();
        }
        _ => segments.push(segment),
    });
    segments.join("/")
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let escaped = (byte == b'%')
            .then(|| bytes.get(index + 1..index + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(str::from_utf8(hex).ok()?, 16).ok());
        if let Some(value) = escaped {
            decoded.push(value);
            index += 3;
        } else {
            decoded.push(byte);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}
