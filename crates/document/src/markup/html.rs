use crunch_core::BoxError;
use htmd::HtmlToMarkdown;
use pulldown_cmark::Parser;
use pulldown_cmark::html::push_html;
use quick_xml::escape::escape;

use crate::config::SKIPPED_HTML_TAGS;
use crate::flow::MARKDOWN_OPTIONS;

pub fn read(html: &str) -> Result<String, BoxError> {
    Ok(HtmlToMarkdown::builder()
        .skip_tags(SKIPPED_HTML_TAGS.to_vec())
        .build()
        .convert(html)?)
}

pub fn write(markdown: &str, title: &str) -> String {
    let mut html =
        String::from("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>");
    html.push_str(&escape(title));
    html.push_str("</title>\n</head>\n<body>\n");
    push_body(&mut html, markdown);
    html.push_str("</body>\n</html>\n");
    html
}

pub fn push_body(html: &mut String, markdown: &str) {
    push_html(html, Parser::new_ext(markdown, MARKDOWN_OPTIONS));
}
