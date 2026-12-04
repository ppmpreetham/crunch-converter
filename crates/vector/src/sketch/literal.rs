use std::iter::Peekable;
use std::str::Chars;

use crate::config::MAX_NESTING;

#[derive(Clone, Debug, PartialEq)]
pub enum Literal {
    Number(f64),
    Text(String),
    List(Vec<Literal>),
    Empty,
}

pub struct Call {
    pub name: String,
    pub args: Vec<Literal>,
}

impl Literal {
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value),
            _ => None,
        }
    }
}

struct Parser<'a> {
    chars: Peekable<Chars<'a>>,
}

pub fn call(line: &str) -> Option<Call> {
    let (name, rest) = line.split_once('(')?;
    let name = name.trim();
    if name.is_empty()
        || !name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return None;
    }
    let mut parser = Parser {
        chars: rest.chars().peekable(),
    };
    let args = parser.sequence(')', 0)?;
    Some(Call {
        name: name.to_owned(),
        args,
    })
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        while self
            .chars
            .next_if(|character| character.is_whitespace())
            .is_some()
        {}
    }

    fn sequence(&mut self, close: char, depth: usize) -> Option<Vec<Literal>> {
        if depth > MAX_NESTING {
            return None;
        }
        let mut items = Vec::new();
        loop {
            self.skip_space();
            if self.chars.next_if_eq(&close).is_some() {
                return Some(items);
            }
            items.push(self.value(depth)?);
            self.skip_space();
            match self.chars.next()? {
                ',' => {}
                character if character == close => return Some(items),
                _ => return None,
            }
        }
    }

    fn value(&mut self, depth: usize) -> Option<Literal> {
        match *self.chars.peek()? {
            '(' => {
                self.chars.next();
                self.sequence(')', depth + 1).map(Literal::List)
            }
            '[' => {
                self.chars.next();
                self.sequence(']', depth + 1).map(Literal::List)
            }
            quote @ ('\'' | '"') => {
                self.chars.next();
                Some(Literal::Text(self.string(quote)))
            }
            character if character.is_ascii_alphabetic() || character == '_' => {
                self.identifier(depth)
            }
            _ => self.number(),
        }
    }

    fn identifier(&mut self, depth: usize) -> Option<Literal> {
        let mut word = String::new();
        while let Some(character) = self
            .chars
            .next_if(|character| character.is_ascii_alphanumeric() || *character == '_')
        {
            word.push(character);
        }
        self.skip_space();
        if self.chars.next_if_eq(&'=').is_some() {
            self.skip_space();
            return self.value(depth);
        }
        Some(match word.as_str() {
            "True" => Literal::Number(1.0),
            "False" => Literal::Number(0.0),
            _ => Literal::Empty,
        })
    }

    fn number(&mut self) -> Option<Literal> {
        let mut word = String::new();
        while let Some(character) = self.chars.next_if(|character| {
            character.is_ascii_digit() || matches!(character, '+' | '-' | '.' | 'e' | 'E')
        }) {
            word.push(character);
        }
        self.chars
            .next_if(|character| matches!(character, 'L' | 'l'));
        word.parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(Literal::Number)
    }

    fn string(&mut self, quote: char) -> String {
        let mut text = String::new();
        while let Some(character) = self.chars.next() {
            match character {
                '\\' => self.escape(&mut text),
                end if end == quote => break,
                other => text.push(other),
            }
        }
        text
    }

    fn escape(&mut self, text: &mut String) {
        match self.chars.next() {
            Some('n') => text.push('\n'),
            Some('t') => text.push('\t'),
            Some('r') => text.push('\r'),
            Some('x') => {
                let digits: String = [self.chars.next(), self.chars.next()]
                    .into_iter()
                    .flatten()
                    .collect();
                if let Some(character) = u32::from_str_radix(&digits, 16)
                    .ok()
                    .and_then(char::from_u32)
                {
                    text.push(character);
                }
            }
            Some(character @ ('\\' | '\'' | '"')) => text.push(character),
            Some(other) => {
                text.push('\\');
                text.push(other);
            }
            None => {}
        }
    }
}
