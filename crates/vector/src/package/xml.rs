use std::borrow::Cow;

use crunch_core::BoxError;
use quick_xml::Reader;
use quick_xml::XmlVersion;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesRef, BytesStart, Event};

use crate::config::{MAX_XML_DEPTH, MAX_XML_NODES};

#[derive(Clone, Debug, Default)]
pub struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Node>,
}

#[derive(Clone, Debug)]
pub enum Node {
    Element(Element),
    Text(String),
}

fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

fn open(start: &BytesStart<'_>) -> Element {
    let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
    let attributes = start
        .attributes()
        .flatten()
        .filter_map(|attribute| {
            let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
            let value = attribute
                .decoded_and_normalized_value(XmlVersion::default(), start.decoder())
                .ok()?;
            Some((key, value.into_owned()))
        })
        .collect();
    Element {
        name,
        attributes,
        children: Vec::new(),
    }
}

fn resolve<'a>(entity: &'a BytesRef<'_>) -> Result<Cow<'a, str>, BoxError> {
    Ok(match entity.resolve_char_ref()? {
        Some(character) => Cow::Owned(character.to_string()),
        None => Cow::Borrowed(resolve_predefined_entity(&entity.decode()?).unwrap_or_default()),
    })
}

fn push(stack: &mut [Element], node: Node) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    }
}

pub fn parse(xml: &str) -> Result<Element, BoxError> {
    let mut reader = Reader::from_str(xml);
    let mut stack = vec![Element::default()];
    let mut nodes = 0usize;
    loop {
        nodes += 1;
        if nodes > MAX_XML_NODES {
            return Err("the XML document is too large".into());
        }
        match reader.read_event()? {
            Event::Start(start) => {
                if stack.len() > MAX_XML_DEPTH {
                    return Err("the XML document is nested too deeply".into());
                }
                stack.push(open(&start));
            }
            Event::Empty(start) => push(&mut stack, Node::Element(open(&start))),
            Event::End(_) => {
                if stack.len() > 1
                    && let Some(element) = stack.pop()
                {
                    push(&mut stack, Node::Element(element));
                }
            }
            Event::Text(text) => push(&mut stack, Node::Text(text.decode()?.into_owned())),
            Event::CData(text) => push(&mut stack, Node::Text(text.decode()?.into_owned())),
            Event::GeneralRef(entity) => {
                push(&mut stack, Node::Text(resolve(&entity)?.into_owned()));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    while stack.len() > 1
        && let Some(element) = stack.pop()
    {
        push(&mut stack, Node::Element(element));
    }
    stack
        .pop()
        .and_then(|document| document.elements().next().cloned())
        .ok_or_else(|| "the XML document has no root element".into())
}

impl Element {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .or_else(|| {
                (!name.contains(':'))
                    .then(|| self.attributes.iter().find(|(key, _)| local(key) == name))
                    .flatten()
            })
            .map(|(_, value)| value.as_str())
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|node| match node {
            Node::Element(element) => Some(element),
            Node::Text(_) => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|element| element.name == name)
    }

    pub fn find(&self, name: &str, depth: usize) -> Option<&Element> {
        if self.name == name {
            return Some(self);
        }
        if depth == 0 {
            return None;
        }
        self.elements()
            .find_map(|element| element.find(name, depth - 1))
    }
}
