use crate::markdown::{Kind, push_block};

#[derive(Default)]
pub struct Text {
    markdown: String,
    paragraph: String,
}

impl Text {
    pub fn push(&mut self, character: char) {
        self.paragraph.push(character);
    }

    pub fn space(&mut self) {
        if !self.paragraph.ends_with(' ') {
            self.paragraph.push(' ');
        }
    }

    pub fn end_paragraph(&mut self, kind: Kind) {
        push_block(&mut self.markdown, kind, &self.paragraph);
        self.paragraph.clear();
    }

    pub fn finish(mut self, kind: Kind) -> String {
        self.end_paragraph(kind);
        self.markdown
    }
}
