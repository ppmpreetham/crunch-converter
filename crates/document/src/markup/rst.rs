use std::iter::repeat_n;

use crate::flow::{Block, Flow, Style};

const UNDERLINES: [char; 4] = ['=', '-', '~', '^'];

pub fn write(flow: &Flow) -> String {
    flow.sections().fold(String::new(), |mut rst, section| {
        match section.block {
            Block::Heading(level) => {
                rst.push_str(section.text);
                rst.push('\n');
                rst.extend(repeat_n(
                    UNDERLINES[usize::from(level.clamp(1, 4) - 1)],
                    section.text.chars().count(),
                ));
            }
            Block::Code => {
                rst.push_str("::\n\n");
                section.text.lines().for_each(|line| {
                    rst.push_str("    ");
                    rst.push_str(line);
                    rst.push('\n');
                });
            }
            Block::Item | Block::Quote | Block::Paragraph => {
                rst.push_str(match section.block {
                    Block::Item => "- ",
                    Block::Quote => "    ",
                    _ => "",
                });
                section
                    .runs()
                    .for_each(|(style, text)| push_run(&mut rst, style, text));
            }
        }
        rst.push_str("\n\n");
        rst
    })
}

fn push_run(rst: &mut String, style: Style, text: &str) {
    let marker = match style {
        Style { code: true, .. } => "``",
        Style { bold: true, .. } => "**",
        Style { italic: true, .. } => "*",
        Style { .. } => "",
    };
    rst.push_str(marker);
    rst.push_str(text);
    rst.push_str(marker);
}
