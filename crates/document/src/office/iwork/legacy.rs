use std::fmt::Write;

use crunch_core::BoxError;
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::markdown::{Kind, push_block};

const PARAGRAPH: &[u8] = b"p";
const TEXT_STORAGE: &[u8] = b"text-storage";
const SLIDE_LIST: &[u8] = b"slide-list";
const SLIDE: &[u8] = b"slide";
const HIDDEN: [&[u8]; 3] = [b"notes", b"sticky-notes", b"slide-number-placeholder"];
const LINE_BREAKS: [&[u8]; 2] = [b"br", b"lnbr"];
const TAB: &[u8] = b"tab";
const BODY_DEPTH: usize = 1;

#[derive(Clone, Copy)]
pub enum Layout {
    Pages,
    Keynote,
}

pub fn read(xml: &str, layout: Layout) -> Result<String, BoxError> {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Vec<u8>> = Vec::new();
    let mut markdown = String::new();
    let mut line = String::new();
    let mut slides = 0;
    loop {
        match reader.read_event()? {
            Event::Start(element) => {
                let name = element.local_name().as_ref().to_vec();
                if matches!(layout, Layout::Keynote)
                    && name == SLIDE
                    && stack.iter().any(|open| open == SLIDE_LIST)
                {
                    slides += 1;
                    write!(markdown, "## Slide {slides}\n\n")?;
                }
                stack.push(name);
            }
            Event::Empty(element) if visible(&stack, layout) => {
                let name = element.local_name();
                if LINE_BREAKS.contains(&name.as_ref()) {
                    line.push('\n');
                } else if name.as_ref() == TAB {
                    line.push('\t');
                }
            }
            Event::End(_) => {
                if stack.last().is_some_and(|name| name == PARAGRAPH) && visible(&stack, layout) {
                    push_block(&mut markdown, Kind::Paragraph, &line);
                }
                if stack.last().is_some_and(|name| name == PARAGRAPH) {
                    line.clear();
                }
                stack.pop();
            }
            Event::Text(text) if visible(&stack, layout) => line.push_str(&text.decode()?),
            Event::CData(text) if visible(&stack, layout) => line.push_str(&text.decode()?),
            Event::GeneralRef(entity) if visible(&stack, layout) => {
                if let Some(character) = entity.resolve_char_ref()? {
                    line.push(character);
                } else if let Some(text) =
                    quick_xml::escape::resolve_predefined_entity(&entity.decode()?)
                {
                    line.push_str(text);
                }
            }
            Event::Eof => return Ok(markdown),
            _ => {}
        }
    }
}

fn visible(stack: &[Vec<u8>], layout: Layout) -> bool {
    if !stack.iter().any(|name| name == PARAGRAPH) {
        return false;
    }
    match layout {
        Layout::Pages => stack
            .get(BODY_DEPTH)
            .is_some_and(|name| name == TEXT_STORAGE),
        Layout::Keynote => {
            stack.iter().any(|name| name == SLIDE_LIST)
                && !stack.iter().any(|name| HIDDEN.contains(&name.as_slice()))
        }
    }
}
