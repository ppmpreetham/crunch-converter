use std::borrow::Cow;

use crunch_core::BoxError;
use quick_xml::Reader;
use quick_xml::XmlVersion;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesRef, BytesStart, Event};

use crate::markdown::{Kind, push_block};

pub struct Dialect {
    pub paragraphs: &'static [&'static [u8]],
    pub text: Option<&'static [u8]>,
    pub marks: &'static [(&'static [u8], &'static str)],
    pub classify: fn(&BytesStart<'_>) -> Option<Kind>,
}

struct Scanner<'a> {
    dialect: &'a Dialect,
    depth: u16,
    text_depth: u16,
    kind: Option<Kind>,
    line: String,
}

pub fn extract(xml: &str, dialect: &Dialect, markdown: &mut String) -> Result<(), BoxError> {
    let mut reader = Reader::from_str(xml);
    let mut scanner = Scanner {
        dialect,
        depth: 0,
        text_depth: 0,
        kind: None,
        line: String::new(),
    };
    loop {
        match reader.read_event()? {
            Event::Start(element) => scanner.open(&element),
            Event::Empty(element) => scanner.mark(&element),
            Event::End(element) => scanner.close(element.local_name().as_ref(), markdown),
            Event::Text(text) => scanner.push(&text.decode()?),
            Event::CData(text) => scanner.push(&text.decode()?),
            Event::GeneralRef(entity) => scanner.push(&resolve(&entity)?),
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

pub fn attribute(element: &BytesStart<'_>, local_name: &[u8]) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == local_name)
        .and_then(|attribute| {
            attribute
                .decoded_and_normalized_value(XmlVersion::default(), element.decoder())
                .ok()
                .map(Cow::into_owned)
        })
}

pub fn attributes(xml: &str, element: &[u8], name: &[u8]) -> Result<Vec<String>, BoxError> {
    let mut reader = Reader::from_str(xml);
    let mut values = Vec::new();
    loop {
        match reader.read_event()? {
            Event::Start(start) | Event::Empty(start) if start.local_name().as_ref() == element => {
                values.extend(attribute(&start, name));
            }
            Event::Eof => return Ok(values),
            _ => {}
        }
    }
}

fn resolve<'a>(entity: &'a BytesRef<'_>) -> Result<Cow<'a, str>, BoxError> {
    Ok(match entity.resolve_char_ref()? {
        Some(character) => Cow::Owned(character.to_string()),
        None => Cow::Borrowed(resolve_predefined_entity(&entity.decode()?).unwrap_or_default()),
    })
}

impl Scanner<'_> {
    fn open(&mut self, element: &BytesStart<'_>) {
        let name = element.local_name();
        self.classify(element);
        if self.dialect.paragraphs.contains(&name.as_ref()) {
            self.depth += 1;
        }
        if self.dialect.text == Some(name.as_ref()) {
            self.text_depth += 1;
        }
    }

    fn mark(&mut self, element: &BytesStart<'_>) {
        self.classify(element);
        if let Some((_, mark)) = self
            .dialect
            .marks
            .iter()
            .find(|(name, _)| *name == element.local_name().as_ref())
            && self.depth > 0
        {
            self.line.push_str(mark);
        }
    }

    fn classify(&mut self, element: &BytesStart<'_>) {
        if let Some(kind) = (self.dialect.classify)(element) {
            self.kind = Some(kind);
        }
    }

    fn close(&mut self, name: &[u8], markdown: &mut String) {
        if self.dialect.text == Some(name) {
            self.text_depth = self.text_depth.saturating_sub(1);
        }
        if self.dialect.paragraphs.contains(&name) {
            self.depth = self.depth.saturating_sub(1);
            if self.depth == 0 {
                push_block(markdown, self.kind.unwrap_or(Kind::Paragraph), &self.line);
                self.line.clear();
                self.kind = None;
            }
        }
    }

    fn push(&mut self, text: &str) {
        if self.depth > 0 && (self.dialect.text.is_none() || self.text_depth > 0) {
            self.line.push_str(text);
        }
    }
}
