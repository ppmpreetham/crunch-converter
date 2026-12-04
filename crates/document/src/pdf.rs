use std::borrow::Cow;

use crunch_core::BoxError;
use crunch_pdf::{Font, Paragraph, typeset};

use super::config::BULLET;
use super::flow::{Block, Flow};
use crate::markup::{self, Markup};

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    markup::read(&pdf_extract::extract_text_from_mem(input)?, Markup::Text)
}

pub fn write(flow: &Flow) -> Vec<u8> {
    typeset(flow.sections().map(|section| Paragraph {
        text: match section.block {
            Block::Item => Cow::Owned(format!("{BULLET}{}", section.text)),
            _ => Cow::Borrowed(section.text),
        },
        font: match section.block {
            Block::Heading(_) => Font::Bold,
            Block::Code => Font::Mono,
            Block::Paragraph | Block::Item | Block::Quote => Font::Regular,
        },
        size: f32::from(section.block.points()),
    }))
}
