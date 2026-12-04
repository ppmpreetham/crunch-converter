mod html;
mod plain;
mod rst;
mod rtf;
mod tex;

use crunch_core::BoxError;

use crate::flow::Flow;

pub use html::push_body;

#[derive(Clone, Copy)]
pub enum Markup {
    Markdown,
    Text,
    Html,
    Tex,
    Rst,
    Rtf,
}

pub fn read(text: &str, markup: Markup) -> Result<String, BoxError> {
    match markup {
        Markup::Markdown | Markup::Rst => Ok(text.to_owned()),
        Markup::Text => Ok(plain::read(text)),
        Markup::Html => html::read(text),
        Markup::Tex => Ok(tex::read(text)),
        Markup::Rtf => rtf::read(text),
    }
}

pub fn write(markdown: &str, markup: Markup) -> Result<String, BoxError> {
    let flow = || Flow::parse(markdown);
    match markup {
        Markup::Markdown => Ok(markdown.to_owned()),
        Markup::Text => Ok(plain::write(&flow())),
        Markup::Html => Ok(html::write(markdown, flow().title())),
        Markup::Tex => Ok(tex::write(&flow())),
        Markup::Rst => Ok(rst::write(&flow())),
        Markup::Rtf => Ok(rtf::write(&flow())?),
    }
}
