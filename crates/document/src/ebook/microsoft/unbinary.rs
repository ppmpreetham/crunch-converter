use std::mem;

use crunch_core::BoxError;

use crate::config::MAX_EBOOK_DEPTH;

const OPENING: u32 = 1;
const CLOSING: u32 = 2;
const ATOM: u32 = 16;
const CUSTOM: u32 = 0x8000;
const NUMERIC_VALUE: u32 = 0xffff;
const FALLBACK_TAG: &str = "span";
const TAGS: [&str; 109] = [
    "",
    "",
    "",
    "a",
    "acronym",
    "address",
    "applet",
    "area",
    "b",
    "base",
    "basefont",
    "bdo",
    "bgsound",
    "big",
    "blink",
    "blockquote",
    "body",
    "br",
    "button",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "",
    "",
    "dd",
    "del",
    "dfn",
    "dir",
    "div",
    "dl",
    "dt",
    "em",
    "embed",
    "fieldset",
    "font",
    "form",
    "frame",
    "frameset",
    "",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "hr",
    "html",
    "i",
    "iframe",
    "img",
    "input",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "link",
    "tag61",
    "map",
    "tag63",
    "tag64",
    "meta",
    "nextid",
    "nobr",
    "noembed",
    "noframes",
    "noscript",
    "object",
    "ol",
    "option",
    "p",
    "param",
    "plaintext",
    "pre",
    "q",
    "rp",
    "rt",
    "ruby",
    "s",
    "samp",
    "script",
    "select",
    "small",
    "span",
    "strike",
    "strong",
    "style",
    "sub",
    "sup",
    "table",
    "tbody",
    "tc",
    "td",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
    "wbr",
    "",
];

#[derive(Clone, Copy)]
enum State {
    Text,
    Flags,
    Tag,
    Attribute,
    ValueLength,
    Value(u32),
    Numeric,
    CustomTagLength,
    CustomTag(u32),
    CustomAttributeLength,
    CustomAttribute(u32),
}

struct Writer<'a> {
    html: String,
    atoms: &'a [String],
    open: Vec<String>,
    flags: u32,
    tag: String,
    going_down: bool,
}

pub fn to_html(binary: &[u8], atoms: &[String]) -> Result<String, BoxError> {
    let mut writer = Writer {
        html: String::new(),
        atoms,
        open: Vec::new(),
        flags: 0,
        tag: String::new(),
        going_down: false,
    };
    let mut state = State::Text;
    let mut position = 0;
    while position < binary.len() {
        let code = next_char(binary, &mut position)?;
        state = writer.step(state, code)?;
    }
    writer.open.iter().rev().for_each(|tag| {
        writer.html.push_str("</");
        writer.html.push_str(tag);
        writer.html.push('>');
    });
    Ok(writer.html)
}

impl Writer<'_> {
    fn step(&mut self, state: State, code: u32) -> Result<State, BoxError> {
        Ok(match state {
            State::Text => self.text(code),
            State::Flags if code == 0 => State::Text,
            State::Flags => {
                self.flags = code;
                State::Tag
            }
            State::Tag => self.tag(code)?,
            State::Attribute => self.attribute(code)?,
            State::ValueLength => match code {
                1 => State::Attribute,
                NUMERIC_VALUE => State::Numeric,
                _ => State::Value(code.saturating_sub(1)),
            },
            State::Value(count) if count > 1 => State::Value(count - 1),
            State::CustomAttribute(count) if count > 1 => State::CustomAttribute(count - 1),
            State::Value(_) | State::Numeric => State::Attribute,
            State::CustomAttribute(_) => State::ValueLength,
            State::CustomTagLength => {
                self.tag.clear();
                State::CustomTag(code.saturating_sub(1))
            }
            State::CustomTag(count) => {
                self.tag
                    .push(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
                if count > 1 {
                    State::CustomTag(count - 1)
                } else {
                    self.html.push_str(&self.tag);
                    State::Attribute
                }
            }
            State::CustomAttributeLength => State::CustomAttribute(code.saturating_sub(1)),
        })
    }

    fn text(&mut self, code: u32) -> State {
        match code {
            0 => return State::Flags,
            0x0b => self.html.push('\n'),
            _ => match char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER) {
                '<' => self.html.push_str("&lt;"),
                '>' => self.html.push_str("&gt;"),
                character => self.html.push(character),
            },
        }
        State::Text
    }

    fn tag(&mut self, code: u32) -> Result<State, BoxError> {
        if self.flags & OPENING == 0 {
            if self.flags & CLOSING != 0 {
                let tag = self
                    .open
                    .pop()
                    .ok_or("the LIT markup closes a tag it never opened")?;
                self.html.push_str("</");
                self.html.push_str(&tag);
                self.html.push('>');
                self.going_down = false;
            }
            return Ok(State::Text);
        }
        self.html.push('<');
        if self.flags & CLOSING == 0 {
            self.going_down = true;
        }
        if code == CUSTOM {
            return Ok(State::CustomTagLength);
        }
        self.tag = self.name(code);
        self.html.push_str(&self.tag);
        Ok(if code == 0 {
            State::Text
        } else {
            State::Attribute
        })
    }

    fn name(&self, code: u32) -> String {
        let index = usize::try_from(code).unwrap_or(usize::MAX);
        let name = if self.flags & ATOM != 0 {
            index
                .checked_sub(1)
                .and_then(|atom| self.atoms.get(atom))
                .map_or(FALLBACK_TAG, String::as_str)
        } else {
            TAGS.get(index).copied().unwrap_or(FALLBACK_TAG)
        };
        String::from(if name.is_empty() { FALLBACK_TAG } else { name })
    }

    fn attribute(&mut self, code: u32) -> Result<State, BoxError> {
        if code == CUSTOM {
            return Ok(State::CustomAttributeLength);
        }
        if code != 0 {
            return Ok(State::ValueLength);
        }
        if self.going_down {
            if self.open.len() >= MAX_EBOOK_DEPTH * MAX_EBOOK_DEPTH {
                return Err("the LIT markup is nested too deeply".into());
            }
            self.html.push('>');
            self.open.push(mem::take(&mut self.tag));
            self.going_down = false;
        } else {
            self.html.push_str(" />");
        }
        Ok(State::Text)
    }
}

pub fn next_char(bytes: &[u8], position: &mut usize) -> Result<u32, BoxError> {
    let first = *bytes.get(*position).ok_or("the LIT markup is truncated")?;
    let length = match first.leading_ones() {
        0 => 1,
        count @ 2..=6 => usize::try_from(count)?,
        _ => return Err("the LIT markup has an invalid character".into()),
    };
    let continuation = bytes
        .get(*position + 1..*position + length)
        .ok_or("the LIT markup is truncated")?;
    *position += length;
    let lead = match length {
        1 => u32::from(first),
        _ => u32::from(first) & (0x7f >> length),
    };
    continuation.iter().try_fold(lead, |code, &byte| {
        if byte & 0xc0 == 0x80 {
            Ok((code << 6) | u32::from(byte & 0x3f))
        } else {
            Err("the LIT markup has an invalid character".into())
        }
    })
}
