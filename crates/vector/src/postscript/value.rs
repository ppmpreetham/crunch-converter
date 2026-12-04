use std::collections::{BTreeMap, HashMap};
use std::fmt::{self, Display, Formatter};

use super::op::Op;
use super::scanner::Encoding;
use crate::config::{PS_MAX_STRING, PS_STACK_DEPTH};
use crate::number::to_i32;

const MAX_ALLOCATION: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub id: usize,
    pub start: usize,
    pub length: usize,
    pub executable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Null,
    Mark,
    Save,
    Bool(bool),
    Int(i32),
    Real(f64),
    Name(usize, bool),
    Operator(Op),
    Array(Span),
    String(Span),
    Dict(usize),
    File(Encoding),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    Name(usize),
    Int(i32),
    Real(u64),
    Bool(bool),
    Other(usize),
}

#[derive(Debug)]
pub enum Fault {
    Stack,
    Type,
    Range,
    Undefined(String),
    Limit,
    Unsupported(&'static str),
}

pub type Outcome<T> = Result<T, Fault>;

impl Display for Fault {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stack => formatter.write_str("the PostScript program ran out of operands"),
            Self::Type => formatter.write_str("the PostScript program used a wrong operand type"),
            Self::Range => {
                formatter.write_str("the PostScript program used an operand out of range")
            }
            Self::Undefined(name) => {
                write!(
                    formatter,
                    "the PostScript program uses the unsupported name {name}"
                )
            }
            Self::Limit => {
                formatter.write_str("the PostScript program exceeds the interpreter limits")
            }
            Self::Unsupported(what) => {
                write!(formatter, "the PostScript program uses unsupported {what}")
            }
        }
    }
}

#[derive(Default)]
pub struct Memory {
    names: Vec<String>,
    name_ids: HashMap<String, usize>,
    arrays: Vec<Vec<Value>>,
    strings: Vec<Vec<u8>>,
    dicts: Vec<BTreeMap<Key, (Value, Value)>>,
    allocated: usize,
}

impl Span {
    pub fn prefix(self, length: usize) -> Self {
        Self {
            length: length.min(self.length),
            ..self
        }
    }

    pub fn slice(self, start: usize, length: usize) -> Outcome<Self> {
        if start.saturating_add(length) > self.length {
            return Err(Fault::Range);
        }
        Ok(Self {
            start: self.start + start,
            length,
            ..self
        })
    }
}

impl Value {
    pub fn number(&self) -> Outcome<f64> {
        match *self {
            Self::Int(value) => Ok(f64::from(value)),
            Self::Real(value) => Ok(value),
            _ => Err(Fault::Type),
        }
    }

    pub fn integer(&self) -> Outcome<i32> {
        match *self {
            Self::Int(value) => Ok(value),
            _ => Err(Fault::Type),
        }
    }

    pub fn count(&self) -> Outcome<usize> {
        usize::try_from(self.integer()?).map_err(|_| Fault::Range)
    }

    pub fn boolean(&self) -> Outcome<bool> {
        match *self {
            Self::Bool(value) => Ok(value),
            _ => Err(Fault::Type),
        }
    }

    pub fn array(&self) -> Outcome<Span> {
        match *self {
            Self::Array(span) => Ok(span),
            _ => Err(Fault::Type),
        }
    }

    pub fn string(&self) -> Outcome<Span> {
        match *self {
            Self::String(span) => Ok(span),
            _ => Err(Fault::Type),
        }
    }

    pub fn dict(&self) -> Outcome<usize> {
        match *self {
            Self::Dict(id) => Ok(id),
            _ => Err(Fault::Type),
        }
    }

    pub fn is_procedure(&self) -> bool {
        matches!(self, Self::Array(span) if span.executable)
    }

    pub fn executable(self, executable: bool) -> Self {
        match self {
            Self::Name(id, _) => Self::Name(id, executable),
            Self::Array(span) => Self::Array(Span { executable, ..span }),
            Self::String(span) => Self::String(Span { executable, ..span }),
            other => other,
        }
    }

    pub fn is_executable(&self) -> bool {
        match self {
            Self::Name(_, executable) => *executable,
            Self::Array(span) | Self::String(span) => span.executable,
            Self::Operator(_) | Self::File(_) => true,
            _ => false,
        }
    }
}

impl Memory {
    fn charge(&mut self, amount: usize) -> Outcome<()> {
        self.allocated = self.allocated.saturating_add(amount);
        if self.allocated > MAX_ALLOCATION || amount > PS_MAX_STRING {
            return Err(Fault::Limit);
        }
        Ok(())
    }

    pub fn intern(&mut self, name: &str) -> usize {
        if let Some(id) = self.name_ids.get(name) {
            return *id;
        }
        let id = self.names.len();
        self.names.push(name.to_owned());
        self.name_ids.insert(name.to_owned(), id);
        id
    }

    pub fn name(&self, id: usize) -> &str {
        self.names.get(id).map_or("", String::as_str)
    }

    pub fn new_array(&mut self, values: Vec<Value>) -> Outcome<Span> {
        self.charge(values.len())?;
        let span = Span {
            id: self.arrays.len(),
            start: 0,
            length: values.len(),
            executable: false,
        };
        self.arrays.push(values);
        Ok(span)
    }

    pub fn new_string(&mut self, bytes: Vec<u8>) -> Outcome<Span> {
        self.charge(bytes.len() / 8 + 1)?;
        let span = Span {
            id: self.strings.len(),
            start: 0,
            length: bytes.len(),
            executable: false,
        };
        self.strings.push(bytes);
        Ok(span)
    }

    pub fn new_dict(&mut self) -> Outcome<usize> {
        self.charge(1)?;
        self.dicts.push(BTreeMap::new());
        Ok(self.dicts.len() - 1)
    }

    pub fn elements(&self, span: Span) -> &[Value] {
        self.arrays
            .get(span.id)
            .and_then(|array| array.get(span.start..span.start + span.length))
            .unwrap_or_default()
    }

    pub fn element(&self, span: Span, index: usize) -> Outcome<Value> {
        self.elements(span).get(index).copied().ok_or(Fault::Range)
    }

    pub fn set_element(&mut self, span: Span, index: usize, value: Value) -> Outcome<()> {
        if index >= span.length {
            return Err(Fault::Range);
        }
        let slot = self
            .arrays
            .get_mut(span.id)
            .and_then(|array| array.get_mut(span.start + index))
            .ok_or(Fault::Range)?;
        *slot = value;
        Ok(())
    }

    pub fn bytes(&self, span: Span) -> &[u8] {
        self.strings
            .get(span.id)
            .and_then(|string| string.get(span.start..span.start + span.length))
            .unwrap_or_default()
    }

    pub fn set_bytes(&mut self, span: Span, index: usize, bytes: &[u8]) -> Outcome<()> {
        if index.saturating_add(bytes.len()) > span.length {
            return Err(Fault::Range);
        }
        let start = span.start + index;
        let target = self
            .strings
            .get_mut(span.id)
            .and_then(|string| string.get_mut(start..start + bytes.len()))
            .ok_or(Fault::Range)?;
        target.copy_from_slice(bytes);
        Ok(())
    }

    pub fn text(&self, value: Value) -> String {
        match value {
            Value::String(span) => self
                .bytes(span)
                .iter()
                .map(|byte| char::from(*byte))
                .collect(),
            Value::Name(id, _) => self.name(id).to_owned(),
            _ => String::new(),
        }
    }

    pub fn key(&mut self, value: Value) -> Outcome<Key> {
        Ok(match value {
            Value::Name(id, _) => Key::Name(id),
            Value::String(span) => {
                let text = self.text(Value::String(span));
                Key::Name(self.intern(&text))
            }
            Value::Int(number) => Key::Int(number),
            Value::Real(number) if number.fract() == 0.0 && number.abs() < 2e9 => {
                Key::Int(to_i32(number).ok_or(Fault::Range)?)
            }
            Value::Real(number) => Key::Real(number.to_bits()),
            Value::Bool(flag) => Key::Bool(flag),
            Value::Dict(id) => Key::Other(id),
            Value::Null
            | Value::Mark
            | Value::Save
            | Value::Operator(_)
            | Value::Array(_)
            | Value::File(_) => {
                return Err(Fault::Type);
            }
        })
    }

    pub fn lookup(&self, dict: usize, key: Key) -> Option<Value> {
        self.dicts
            .get(dict)
            .and_then(|entries| entries.get(&key))
            .map(|(_, value)| *value)
    }

    pub fn store(&mut self, dict: usize, key: Value, value: Value) -> Outcome<()> {
        let slot = self.key(key)?;
        let entries = self.dicts.get_mut(dict).ok_or(Fault::Range)?;
        if entries.len() >= PS_STACK_DEPTH * 4 && !entries.contains_key(&slot) {
            return Err(Fault::Limit);
        }
        let key = match key {
            Value::String(_) => match slot {
                Key::Name(id) => Value::Name(id, false),
                _ => key,
            },
            other => other,
        };
        entries.insert(slot, (key, value));
        self.allocated = self.allocated.saturating_add(1);
        Ok(())
    }

    pub fn remove(&mut self, dict: usize, key: Key) {
        if let Some(entries) = self.dicts.get_mut(dict) {
            entries.remove(&key);
        }
    }

    pub fn entries(&self, dict: usize) -> Vec<(Value, Value)> {
        self.dicts
            .get(dict)
            .map(|entries| entries.values().copied().collect())
            .unwrap_or_default()
    }

    pub fn dict_len(&self, dict: usize) -> usize {
        self.dicts.get(dict).map_or(0, BTreeMap::len)
    }

    pub fn copy_dict(&mut self, from: usize) -> Outcome<usize> {
        let entries = self.dicts.get(from).cloned().unwrap_or_default();
        self.charge(entries.len() + 1)?;
        self.dicts.push(entries);
        Ok(self.dicts.len() - 1)
    }
}
