use std::borrow::Cow;
use std::iter::from_fn;
use std::mem::replace;

use pdf_writer::{Content, Name, Ref, Str};

use super::config::{
    LINE_HEIGHT, MARGIN, MONO_ADVANCE, PAGE_HEIGHT, PAGE_WIDTH, PARAGRAPH_GAP, SANS_ADVANCE,
};
use super::sheet::Sheet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    Regular,
    Bold,
    Mono,
}

impl Font {
    const ALL: [Self; 3] = [Self::Regular, Self::Bold, Self::Mono];

    const fn name(self) -> Name<'static> {
        match self {
            Self::Regular => Name(b"F1"),
            Self::Bold => Name(b"F2"),
            Self::Mono => Name(b"F3"),
        }
    }

    const fn base(self) -> Name<'static> {
        match self {
            Self::Regular => Name(b"Helvetica"),
            Self::Bold => Name(b"Helvetica-Bold"),
            Self::Mono => Name(b"Courier"),
        }
    }

    const fn advance(self) -> f32 {
        match self {
            Self::Regular | Self::Bold => SANS_ADVANCE,
            Self::Mono => MONO_ADVANCE,
        }
    }
}

pub struct Paragraph<'a> {
    pub text: Cow<'a, str>,
    pub font: Font,
    pub size: f32,
}

struct Typesetter {
    sheet: Sheet,
    fonts: [Ref; 3],
    content: Content,
    top: f32,
}

pub fn typeset<'a>(paragraphs: impl IntoIterator<Item = Paragraph<'a>>) -> Vec<u8> {
    let mut sheet = Sheet::new();
    let fonts = Font::ALL.map(|font| sheet.add_font(font.base()));
    let mut typesetter = Typesetter {
        sheet,
        fonts,
        content: Content::new(),
        top: PAGE_HEIGHT - MARGIN,
    };
    paragraphs
        .into_iter()
        .for_each(|paragraph| typesetter.place(&paragraph));
    typesetter.flush();
    typesetter.sheet.finish()
}

impl Typesetter {
    fn place(&mut self, paragraph: &Paragraph<'_>) {
        let line_height = paragraph.size * LINE_HEIGHT;
        let em = paragraph.size * paragraph.font.advance();
        paragraph
            .text
            .lines()
            .flat_map(|line| wrap(line, em, PAGE_WIDTH - 2.0 * MARGIN))
            .for_each(|line| {
                if self.top - line_height < MARGIN {
                    self.flush();
                }
                self.top -= line_height;
                self.content
                    .begin_text()
                    .set_font(paragraph.font.name(), paragraph.size)
                    .next_line(MARGIN, self.top)
                    .show(Str(&encode(line)))
                    .end_text();
            });
        self.top -= paragraph.size * PARAGRAPH_GAP;
    }

    fn flush(&mut self) {
        let fonts = self.fonts;
        self.sheet.add_page(
            (PAGE_WIDTH, PAGE_HEIGHT),
            replace(&mut self.content, Content::new()),
            |mut resources| {
                resources
                    .fonts()
                    .pairs(Font::ALL.map(Font::name).into_iter().zip(fonts));
            },
        );
        self.top = PAGE_HEIGHT - MARGIN;
    }
}

fn wrap(line: &str, em: f32, limit: f32) -> impl Iterator<Item = &str> {
    let mut rest = line;
    from_fn(move || {
        (!rest.is_empty()).then(|| {
            let cut = rest
                .char_indices()
                .zip((1..).map(|count: u16| f32::from(count) * em))
                .find(|(_, width)| *width > limit)
                .map_or(rest.len(), |((index, _), _)| {
                    rest[..index]
                        .rfind(' ')
                        .filter(|&space| space > 0)
                        .unwrap_or(index)
                });
            let (head, tail) = rest.split_at(cut);
            rest = tail.trim_start();
            head
        })
    })
}

fn encode(line: &str) -> Vec<u8> {
    line.chars().map(win_ansi).collect()
}

fn win_ansi(character: char) -> u8 {
    match character {
        '\t' => b' ',
        '\u{20ac}' => 0x80,
        '\u{2026}' => 0x85,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201c}' => 0x93,
        '\u{201d}' => 0x94,
        '\u{2022}' => 0x95,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        other => u8::try_from(other)
            .ok()
            .filter(|byte| *byte >= 0x20 && !(0x7f..0xa0).contains(byte))
            .unwrap_or(b'?'),
    }
}
