use std::iter::repeat_n;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Paragraph,
    Heading(u8),
    Item,
}

pub fn push_block(markdown: &mut String, kind: Kind, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    match kind {
        Kind::Paragraph => {}
        Kind::Heading(level) => {
            markdown.extend(repeat_n('#', usize::from(level.clamp(1, 6))));
            markdown.push(' ');
        }
        Kind::Item => markdown.push_str("- "),
    }
    text.chars().for_each(|character| {
        if matches!(
            character,
            '\\' | '*' | '_' | '`' | '[' | ']' | '<' | '>' | '#' | '|'
        ) {
            markdown.push('\\');
        }
        markdown.push(character);
    });
    markdown.push_str("\n\n");
}
