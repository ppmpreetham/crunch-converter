use crate::config::BULLET;
use crate::flow::{Block, Flow};
use crate::markdown::{Kind, push_block};

pub fn read(text: &str) -> String {
    let mut markdown = String::new();
    text.replace("\r\n", "\n")
        .split("\n\n")
        .for_each(|paragraph| push_block(&mut markdown, Kind::Paragraph, paragraph));
    markdown
}

pub fn write(flow: &Flow) -> String {
    flow.sections().fold(String::new(), |mut text, section| {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        if section.block == Block::Item {
            text.push_str(BULLET);
        }
        text.push_str(section.text);
        text
    })
}
