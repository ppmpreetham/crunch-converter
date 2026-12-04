use std::fmt::{self, Write};

use crunch_core::BoxError;
use rtf_parser::RtfDocument;

use super::plain;
use crate::config::{BULLET, MONO_FONT};
use crate::flow::{Block, Flow, Style};

pub fn read(rtf: &str) -> Result<String, BoxError> {
    let document = RtfDocument::try_from(rtf).map_err(|error| format!("{error:?}"))?;
    Ok(plain::read(&document.get_text()))
}

pub fn write(flow: &Flow) -> Result<String, fmt::Error> {
    let mut rtf = String::new();
    writeln!(
        rtf,
        "{{\\rtf1\\ansi\\deff0{{\\fonttbl{{\\f0\\fswiss Helvetica;}}{{\\f1\\fmodern {MONO_FONT};}}}}"
    )?;
    flow.sections().try_for_each(|section| {
        write!(
            rtf,
            "\\pard\\sa180\\fs{} ",
            u16::from(section.block.points()) * 2
        )?;
        match section.block {
            Block::Heading(_) => rtf.push_str("\\b "),
            Block::Item => push_text(&mut rtf, BULLET),
            Block::Quote => rtf.push_str("\\li720 "),
            Block::Paragraph | Block::Code => {}
        }
        section.runs().for_each(|(style, text)| {
            push_run(&mut rtf, style, section.block == Block::Code, text);
        });
        rtf.push_str(match section.block {
            Block::Heading(_) => "\\b0\\par\n",
            _ => "\\par\n",
        });
        Ok(())
    })?;
    rtf.push('}');
    Ok(rtf)
}

fn push_run(rtf: &mut String, style: Style, code_block: bool, text: &str) {
    rtf.push('{');
    let start = rtf.len();
    [
        (style.bold, "\\b"),
        (style.italic, "\\i"),
        (style.code || code_block, "\\f1"),
    ]
    .iter()
    .filter(|(enabled, _)| *enabled)
    .for_each(|(_, control)| rtf.push_str(control));
    if rtf.len() > start {
        rtf.push(' ');
    }
    push_text(rtf, text);
    rtf.push('}');
}

fn push_text(rtf: &mut String, text: &str) {
    text.encode_utf16()
        .for_each(|unit| match char::from_u32(u32::from(unit)) {
            Some(character @ ('\\' | '{' | '}')) => {
                rtf.push('\\');
                rtf.push(character);
            }
            Some('\n') => rtf.push_str("\\line "),
            Some('\t') => rtf.push_str("\\tab "),
            Some(character) if character.is_ascii() => rtf.push(character),
            _ => {
                rtf.push_str("\\u");
                rtf.push_str(&i16::from_ne_bytes(unit.to_ne_bytes()).to_string());
                rtf.push('?');
            }
        });
}
