use std::iter::Peekable;
use std::str::Chars;

use crunch_core::BoxError;

use crate::ebook::codec::windows1252;
use crate::markup::{self, Markup};

const COMMENT: &str = "\\v";
const NOTE_TAGS: [&str; 4] = ["<footnote", "</footnote", "<sidebar", "</sidebar"];
const CHAPTER_LEVEL: u8 = 1;
const SUBHEADING_BASE: u8 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Bold,
    Italic,
    Underline,
    Strike,
    Superscript,
    Subscript,
}

impl Style {
    fn tag(self) -> &'static str {
        match self {
            Self::Bold => "b",
            Self::Italic => "i",
            Self::Underline => "u",
            Self::Strike => "del",
            Self::Superscript => "sup",
            Self::Subscript => "sub",
        }
    }
}

#[derive(Default)]
struct Converter {
    html: String,
    line: String,
    styles: Vec<Style>,
    heading: Option<u8>,
    line_heading: Option<u8>,
    has_text: bool,
}

pub fn read(pml: &str) -> Result<String, BoxError> {
    markup::read(&to_html(pml), Markup::Html)
}

pub fn to_html(pml: &str) -> String {
    let mut converter = Converter::default();
    strip_note_tags(&pml.split(COMMENT).step_by(2).collect::<String>())
        .lines()
        .for_each(|line| converter.convert_line(line));
    converter.html
}

fn strip_note_tags(pml: &str) -> String {
    let mut text = String::with_capacity(pml.len());
    let mut rest = pml;
    while let Some(start) = rest.find('<') {
        let (before, tag) = rest.split_at(start);
        text.push_str(before);
        rest = if NOTE_TAGS.iter().any(|name| tag.starts_with(name)) {
            tag.find('>')
                .map_or("", |end| tag.get(end + 1..).unwrap_or_default())
        } else {
            text.push('<');
            tag.get(1..).unwrap_or_default()
        };
    }
    text.push_str(rest);
    text
}

impl Converter {
    fn convert_line(&mut self, line: &str) {
        self.line.clear();
        self.has_text = false;
        self.line_heading = self.heading;
        self.open_styles();
        let mut chars = line.chars().peekable();
        while let Some(character) = chars.next() {
            match character {
                '\\' => self.code(&mut chars),
                _ => self.push_char(character),
            }
        }
        self.close_styles();
        self.flush();
    }

    fn flush(&mut self) {
        if !self.has_text {
            return;
        }
        let tag = self
            .line_heading
            .map_or_else(|| String::from("p"), |level| format!("h{level}"));
        self.html.push('<');
        self.html.push_str(&tag);
        self.html.push('>');
        self.html.push_str(&self.line);
        self.html.push_str("</");
        self.html.push_str(&tag);
        self.html.push_str(">\n");
    }

    fn code(&mut self, chars: &mut Peekable<Chars<'_>>) {
        let Some(code) = chars.next() else {
            return;
        };
        match code {
            'x' => self.toggle_heading(CHAPTER_LEVEL),
            'X' => {
                if let Some(level) = chars.next_if(char::is_ascii_digit).and_then(heading_level) {
                    self.toggle_heading(level);
                }
            }
            'i' | 'I' => self.toggle(Style::Italic),
            'b' | 'B' => self.toggle(Style::Bold),
            'u' => self.toggle(Style::Underline),
            'o' => self.toggle(Style::Strike),
            'S' => self.small(chars),
            'F' | 'C' => {
                chars.next();
                value(chars);
            }
            'q' | 'T' | 'm' | 'Q' => {
                value(chars);
            }
            'w' => self.rule(chars),
            'a' => self.escaped(
                number(chars, 3, 10)
                    .and_then(|code| u8::try_from(code).ok())
                    .map(windows1252::character),
            ),
            'U' => self.escaped(number(chars, 4, 16).and_then(char::from_u32)),
            '\\' => self.push_char('\\'),
            _ => {}
        }
    }

    fn small(&mut self, chars: &mut Peekable<Chars<'_>>) {
        match chars.next() {
            Some('p') => self.toggle(Style::Superscript),
            Some('b') => self.toggle(Style::Subscript),
            Some('d') => {
                value(chars);
            }
            _ => {}
        }
    }

    fn rule(&mut self, chars: &mut Peekable<Chars<'_>>) {
        value(chars);
        self.line.push_str("<hr>");
        self.has_text = true;
    }

    fn escaped(&mut self, character: Option<char>) {
        if let Some(character) = character {
            self.push_char(character);
        }
    }

    fn toggle_heading(&mut self, level: u8) {
        if self.heading == Some(level) {
            self.heading = None;
        } else {
            self.heading = Some(level);
            self.line_heading = Some(level);
        }
    }

    fn toggle(&mut self, style: Style) {
        self.close_styles();
        match self.styles.iter().position(|&active| active == style) {
            Some(index) => {
                self.styles.remove(index);
            }
            None => self.styles.push(style),
        }
        self.open_styles();
    }

    fn open_styles(&mut self) {
        self.styles.iter().for_each(|style| {
            self.line.push('<');
            self.line.push_str(style.tag());
            self.line.push('>');
        });
    }

    fn close_styles(&mut self) {
        self.styles.iter().rev().for_each(|style| {
            self.line.push_str("</");
            self.line.push_str(style.tag());
            self.line.push('>');
        });
    }

    fn push_char(&mut self, character: char) {
        match character {
            '&' => self.line.push_str("&amp;"),
            '<' => self.line.push_str("&lt;"),
            '>' => self.line.push_str("&gt;"),
            _ => self.line.push(character),
        }
        self.has_text |= !character.is_whitespace();
    }
}

fn heading_level(digit: char) -> Option<u8> {
    let level = u8::try_from(digit.to_digit(10)?).ok()?;
    (level <= 4).then_some(level + SUBHEADING_BASE)
}

fn value(chars: &mut Peekable<Chars<'_>>) -> Option<String> {
    let mut probe = chars.clone();
    while probe.next_if_eq(&' ').is_some() {}
    probe.next_if_eq(&'=')?;
    while probe.next_if_eq(&' ').is_some() {}
    probe.next_if_eq(&'"')?;
    let mut text = String::new();
    loop {
        match probe.next()? {
            '"' => break,
            character => text.push(character),
        }
    }
    *chars = probe;
    Some(text)
}

fn number(chars: &mut Peekable<Chars<'_>>, digits: usize, radix: u32) -> Option<u32> {
    let mut probe = chars.clone();
    let text: String = probe.by_ref().take(digits).collect();
    let code = (text.len() == digits)
        .then(|| u32::from_str_radix(&text, radix).ok())
        .flatten()?;
    *chars = probe;
    Some(code)
}
