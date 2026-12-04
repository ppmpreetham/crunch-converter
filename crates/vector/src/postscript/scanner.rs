use crunch_core::BoxError;

use crate::config::PS_MAX_STRING;

const NEWLINE: u8 = 0x0A;
const RETURN: u8 = 0x0D;

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Int(i32),
    Real(f64),
    Name(String),
    Literal(String),
    Immediate(String),
    String(Vec<u8>),
    ProcStart,
    ProcEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Raw,
    Hex,
    Ascii85,
}

pub struct Scanner<'a> {
    data: &'a [u8],
    position: usize,
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | b'\0')
}

fn is_delimiter(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn hex_value(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

pub fn number(word: &str) -> Option<Token> {
    if let Ok(value) = word.parse::<i32>() {
        return Some(Token::Int(value));
    }
    if let Some((base, digits)) = word.split_once('#') {
        let base = base
            .parse::<u32>()
            .ok()
            .filter(|base| (2..=36).contains(base))?;
        let value = u32::from_str_radix(digits, base).ok()?;
        return Some(Token::Int(i32::from_ne_bytes(value.to_ne_bytes())));
    }
    let numeric = word.bytes().any(|byte| byte.is_ascii_digit())
        && word
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'+' | b'-' | b'.' | b'e' | b'E'));
    numeric
        .then(|| word.parse::<f64>().ok())
        .flatten()
        .filter(|value| value.is_finite())
        .map(Token::Real)
}

impl<'a> Scanner<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.data.get(self.position).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.position += 1;
        Some(byte)
    }

    fn skip_space(&mut self) {
        while let Some(byte) = self.peek() {
            if is_space(byte) {
                self.position += 1;
            } else if byte == b'%' {
                self.skip_line();
            } else {
                break;
            }
        }
    }

    fn skip_line(&mut self) {
        while let Some(byte) = self.bump() {
            if byte == b'\n' || byte == b'\r' {
                if byte == b'\r' && self.peek() == Some(b'\n') {
                    self.position += 1;
                }
                break;
            }
        }
    }

    fn word(&mut self) -> String {
        let start = self.position;
        while self
            .peek()
            .is_some_and(|byte| !is_space(byte) && !is_delimiter(byte))
        {
            self.position += 1;
        }
        let word = String::from_utf8_lossy(self.data.get(start..self.position).unwrap_or_default())
            .into_owned();
        if let Some(byte) = self.peek()
            && is_space(byte)
        {
            self.position += 1;
            if byte == b'\r' && self.peek() == Some(b'\n') {
                self.position += 1;
            }
        }
        word
    }

    pub fn next(&mut self) -> Result<Option<Token>, BoxError> {
        self.skip_space();
        let Some(byte) = self.peek() else {
            return Ok(None);
        };
        Ok(Some(match byte {
            b'(' => {
                self.position += 1;
                Token::String(self.literal_string()?)
            }
            b'<' => self.angle(),
            b'>' => {
                self.position += 1;
                if self.peek() == Some(b'>') {
                    self.position += 1;
                }
                Token::Name(">>".into())
            }
            b'{' | b'}' | b'[' | b']' => {
                self.position += 1;
                match byte {
                    b'{' => Token::ProcStart,
                    b'}' => Token::ProcEnd,
                    b'[' => Token::Name("[".into()),
                    _ => Token::Name("]".into()),
                }
            }
            b')' => return Err("unbalanced ')' in PostScript".into()),
            b'/' => {
                self.position += 1;
                if self.peek() == Some(b'/') {
                    self.position += 1;
                    Token::Immediate(self.word())
                } else {
                    Token::Literal(self.word())
                }
            }
            _ => {
                let word = self.word();
                number(&word).unwrap_or(Token::Name(word))
            }
        }))
    }

    fn angle(&mut self) -> Token {
        self.position += 1;
        match self.peek() {
            Some(b'<') => {
                self.position += 1;
                Token::Name("<<".into())
            }
            Some(b'~') => {
                self.position += 1;
                Token::String(self.ascii85(PS_MAX_STRING))
            }
            _ => Token::String(self.hex_string()),
        }
    }

    fn hex_string(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut high: Option<u8> = None;
        while let Some(byte) = self.bump() {
            if byte == b'>' {
                break;
            }
            if let Some(value) = hex_value(byte) {
                match high.take() {
                    Some(first) => out.push(first << 4 | value),
                    None => high = Some(value),
                }
            }
        }
        out.extend(high.map(|first| first << 4));
        out
    }

    fn literal_string(&mut self) -> Result<Vec<u8>, BoxError> {
        let mut out = Vec::new();
        let mut depth = 1usize;
        while let Some(byte) = self.bump() {
            if out.len() > PS_MAX_STRING {
                return Err("a PostScript string is too long".into());
            }
            match byte {
                b'(' => {
                    depth += 1;
                    out.push(byte);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(out);
                    }
                    out.push(byte);
                }
                b'\\' => self.escape(&mut out),
                _ => out.push(byte),
            }
        }
        Ok(out)
    }

    fn escape(&mut self, out: &mut Vec<u8>) {
        let Some(byte) = self.bump() else {
            return;
        };
        match byte {
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'b' => out.push(0x08),
            b'f' => out.push(0x0c),
            b'\r' => {
                if self.peek() == Some(b'\n') {
                    self.position += 1;
                }
            }
            b'\n' => {}
            b'0'..=b'7' => {
                let mut value = u32::from(byte - b'0');
                for _ in 0..2 {
                    match self.peek() {
                        Some(digit @ b'0'..=b'7') => {
                            value = value * 8 + u32::from(digit - b'0');
                            self.position += 1;
                        }
                        _ => break,
                    }
                }
                out.push(value.to_le_bytes()[0]);
            }
            other => out.push(other),
        }
    }

    pub fn read(&mut self, encoding: Encoding, count: usize) -> Vec<u8> {
        match encoding {
            Encoding::Raw => {
                let end = self.position.saturating_add(count).min(self.data.len());
                let bytes = self
                    .data
                    .get(self.position..end)
                    .unwrap_or_default()
                    .to_vec();
                self.position = end;
                bytes
            }
            Encoding::Hex => self.hex_bytes(count),
            Encoding::Ascii85 => self.ascii85(count),
        }
    }

    fn hex_bytes(&mut self, count: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(count.min(PS_MAX_STRING));
        let mut high: Option<u8> = None;
        while out.len() < count {
            let Some(byte) = self.bump() else {
                break;
            };
            if byte == b'>' {
                break;
            }
            if let Some(value) = hex_value(byte) {
                match high.take() {
                    Some(first) => out.push(first << 4 | value),
                    None => high = Some(value),
                }
            }
        }
        out
    }

    fn ascii85(&mut self, count: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut group: Vec<u32> = Vec::with_capacity(5);
        while out.len() < count {
            let Some(byte) = self.bump() else {
                break;
            };
            match byte {
                b'~' => {
                    if self.peek() == Some(b'>') {
                        self.position += 1;
                    }
                    break;
                }
                b'z' if group.is_empty() => out.extend_from_slice(&[0; 4]),
                b'!'..=b'u' => {
                    group.push(u32::from(byte - b'!'));
                    if group.len() == 5 {
                        out.extend_from_slice(&ascii85_group(&group));
                        group.clear();
                    }
                }
                _ => {}
            }
        }
        if group.len() > 1 {
            let used = group.len() - 1;
            group.resize(5, 84);
            out.extend_from_slice(ascii85_group(&group).get(..used).unwrap_or_default());
        }
        out
    }

    pub fn read_line(&mut self) -> Vec<u8> {
        let start = self.position;
        self.skip_line();
        let mut line = self.data.get(start..self.position).unwrap_or_default();
        while let Some((last, rest)) = line.split_last()
            && (*last == NEWLINE || *last == RETURN)
        {
            line = rest;
        }
        line.to_vec()
    }
}

fn ascii85_group(group: &[u32]) -> [u8; 4] {
    group
        .iter()
        .fold(0u32, |value, digit| {
            value.wrapping_mul(85).wrapping_add(*digit)
        })
        .to_be_bytes()
}
