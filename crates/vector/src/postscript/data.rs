use super::op::{DataOp, DictOp};
use super::runtime::Core;
use super::value::{Fault, Outcome, Value};
use crate::config::PS_MAX_STRING;
use crate::number::Num;

const SPARE_CAPACITY: usize = 16;

impl Core<'_> {
    fn new_name(&mut self, text: &str) -> Value {
        Value::Name(self.memory.intern(text), false)
    }

    fn type_name(value: Value) -> &'static str {
        match value {
            Value::Null => "nulltype",
            Value::Mark => "marktype",
            Value::Save => "savetype",
            Value::Bool(_) => "booleantype",
            Value::Int(_) => "integertype",
            Value::Real(_) => "realtype",
            Value::Name(..) => "nametype",
            Value::Operator(_) => "operatortype",
            Value::Array(_) => "arraytype",
            Value::String(_) => "stringtype",
            Value::Dict(_) => "dicttype",
            Value::File(_) => "filetype",
        }
    }

    fn display(&self, value: Value) -> String {
        match value {
            Value::Int(number) => number.to_string(),
            Value::Real(number) => Num(number).to_string(),
            Value::Bool(flag) => flag.to_string(),
            Value::Name(..) | Value::String(_) => self.memory.text(value),
            Value::Operator(_) => "--operator--".to_owned(),
            _ => "--nostringval--".to_owned(),
        }
    }

    pub fn data(&mut self, op: DataOp) -> Outcome<()> {
        match op {
            DataOp::Type => {
                let value = self.pop()?;
                let name = self.new_name(Self::type_name(value));
                self.push(name)
            }
            DataOp::Cvx | DataOp::Cvlit => {
                let value = self.pop()?;
                self.push(value.executable(op == DataOp::Cvx))
            }
            DataOp::Xcheck => {
                let value = self.pop()?;
                self.push(Value::Bool(value.is_executable()))
            }
            DataOp::Cvn => {
                let value = self.pop()?;
                let text = self.memory.text(value);
                let name = Value::Name(self.memory.intern(&text), value.is_executable());
                self.push(name)
            }
            DataOp::Cvs => self.cvs(),
            DataOp::Length => self.length(),
            DataOp::Get => self.get(),
            DataOp::Put => self.put(),
            DataOp::GetInterval => self.get_interval(),
            DataOp::PutInterval => self.put_interval(),
            DataOp::Aload => self.aload(),
            DataOp::Astore => self.astore(),
            DataOp::Array | DataOp::String => self.allocate(op),
            DataOp::ArrayEnd => self.array_end(),
            DataOp::DictEnd => self.dict_end(),
            DataOp::Null => self.push(Value::Null),
            DataOp::Identity => {
                self.operands.last().ok_or(Fault::Stack)?;
                Ok(())
            }
            DataOp::Search => self.search(),
        }
    }

    fn cvs(&mut self) -> Outcome<()> {
        let target = self.pop()?.string()?;
        let value = self.pop()?;
        let text = self.display(value);
        let bytes: Vec<u8> = text
            .chars()
            .map(|character| u8::try_from(character).unwrap_or(b'?'))
            .collect();
        self.memory.set_bytes(target, 0, &bytes)?;
        self.push(Value::String(target.prefix(bytes.len())))
    }

    fn length(&mut self) -> Outcome<()> {
        let length = match self.pop()? {
            Value::Array(span) | Value::String(span) => span.length,
            Value::Dict(dict) => self.memory.dict_len(dict),
            Value::Name(id, _) => self.memory.name(id).len(),
            _ => return Err(Fault::Type),
        };
        self.push(Value::Int(i32::try_from(length).map_err(|_| Fault::Range)?))
    }

    fn get(&mut self) -> Outcome<()> {
        let key = self.pop()?;
        let value = match self.pop()? {
            Value::Array(span) => self.memory.element(span, key.count()?)?,
            Value::String(span) => {
                let byte = *self
                    .memory
                    .bytes(span)
                    .get(key.count()?)
                    .ok_or(Fault::Range)?;
                Value::Int(i32::from(byte))
            }
            Value::Dict(dict) => {
                let slot = self.memory.key(key)?;
                self.memory
                    .lookup(dict, slot)
                    .ok_or_else(|| Fault::Undefined(self.memory.text(key)))?
            }
            _ => return Err(Fault::Type),
        };
        self.push(value)
    }

    fn put(&mut self) -> Outcome<()> {
        let value = self.pop()?;
        let key = self.pop()?;
        match self.pop()? {
            Value::Array(span) => self.memory.set_element(span, key.count()?, value),
            Value::String(span) => {
                let byte = u8::try_from(value.integer()? & 0xFF).map_err(|_| Fault::Range)?;
                self.memory.set_bytes(span, key.count()?, &[byte])
            }
            Value::Dict(dict) => self.memory.store(dict, key, value),
            _ => Err(Fault::Type),
        }
    }

    fn get_interval(&mut self) -> Outcome<()> {
        let count = self.pop_count()?;
        let start = self.pop_count()?;
        let value = match self.pop()? {
            Value::Array(span) => Value::Array(span.slice(start, count)?),
            Value::String(span) => Value::String(span.slice(start, count)?),
            _ => return Err(Fault::Type),
        };
        self.push(value)
    }

    fn put_interval(&mut self) -> Outcome<()> {
        let source = self.pop()?;
        let start = self.pop_count()?;
        match (self.pop()?, source) {
            (Value::Array(target), Value::Array(source)) => {
                let values = self.memory.elements(source).to_vec();
                values
                    .into_iter()
                    .enumerate()
                    .try_for_each(|(index, value)| {
                        self.memory.set_element(target, start + index, value)
                    })
            }
            (Value::String(target), Value::String(source)) => {
                let bytes = self.memory.bytes(source).to_vec();
                self.memory.set_bytes(target, start, &bytes)
            }
            _ => Err(Fault::Type),
        }
    }

    fn aload(&mut self) -> Outcome<()> {
        let span = self.pop()?.array()?;
        let values = self.memory.elements(span).to_vec();
        values.into_iter().try_for_each(|value| self.push(value))?;
        self.push(Value::Array(span))
    }

    fn astore(&mut self) -> Outcome<()> {
        let span = self.pop()?.array()?;
        let start = self
            .operands
            .len()
            .checked_sub(span.length)
            .ok_or(Fault::Stack)?;
        let values = self.operands.split_off(start);
        values
            .into_iter()
            .enumerate()
            .try_for_each(|(index, value)| self.memory.set_element(span, index, value))?;
        self.push(Value::Array(span))
    }

    fn allocate(&mut self, op: DataOp) -> Outcome<()> {
        let count = self.pop_count()?;
        if count > PS_MAX_STRING {
            return Err(Fault::Limit);
        }
        let value = if op == DataOp::Array {
            Value::Array(self.memory.new_array(vec![Value::Null; count])?)
        } else {
            Value::String(self.memory.new_string(vec![0; count])?)
        };
        self.push(value)
    }

    fn array_end(&mut self) -> Outcome<()> {
        let mark = self.mark_position()?;
        let values = self.operands.split_off(mark + 1);
        self.operands.truncate(mark);
        let span = self.memory.new_array(values)?;
        self.push(Value::Array(span))
    }

    fn dict_end(&mut self) -> Outcome<()> {
        let mark = self.mark_position()?;
        let values = self.operands.split_off(mark + 1);
        self.operands.truncate(mark);
        let dict = self.memory.new_dict()?;
        values
            .as_chunks::<2>()
            .0
            .iter()
            .try_for_each(|pair| self.memory.store(dict, pair[0], pair[1]))?;
        self.push(Value::Dict(dict))
    }

    fn search(&mut self) -> Outcome<()> {
        let seek = self.pop()?.string()?;
        let string = self.pop()?.string()?;
        let needle = self.memory.bytes(seek).to_vec();
        let found = (!needle.is_empty())
            .then(|| {
                self.memory
                    .bytes(string)
                    .windows(needle.len())
                    .position(|window| window == needle.as_slice())
            })
            .flatten();
        let Some(index) = found else {
            self.push(Value::String(string))?;
            return self.push(Value::Bool(false));
        };
        let after = index + needle.len();
        self.push(Value::String(string.slice(after, string.length - after)?))?;
        self.push(Value::String(string.slice(index, needle.len())?))?;
        self.push(Value::String(string.slice(0, index)?))?;
        self.push(Value::Bool(true))
    }

    pub fn dictionary(&mut self, op: DictOp) -> Outcome<()> {
        match op {
            DictOp::Dict => {
                self.pop_count()?;
                let dict = self.memory.new_dict()?;
                self.push(Value::Dict(dict))
            }
            DictOp::Begin => {
                let dict = self.pop()?.dict()?;
                self.begin(dict)
            }
            DictOp::End => {
                if self.dicts.len() > 2 {
                    self.dicts.pop();
                }
                Ok(())
            }
            DictOp::Def => {
                let value = self.pop()?;
                let key = self.pop()?;
                let dict = self.current_dict();
                self.memory.store(dict, key, value)
            }
            DictOp::Load => {
                let key = self.pop()?;
                let value = self.find(key)?.map(|(_, value)| value);
                self.push(value.ok_or_else(|| Fault::Undefined(self.memory.text(key)))?)
            }
            DictOp::Store => {
                let value = self.pop()?;
                let key = self.pop()?;
                let dict = self
                    .find(key)?
                    .map_or(self.current_dict(), |(dict, _)| dict);
                self.memory.store(dict, key, value)
            }
            DictOp::Where => self.where_op(),
            DictOp::Known => {
                let key = self.pop()?;
                let dict = self.pop()?.dict()?;
                let slot = self.memory.key(key)?;
                self.push(Value::Bool(self.memory.lookup(dict, slot).is_some()))
            }
            DictOp::Undef => {
                let key = self.pop()?;
                let dict = self.pop()?.dict()?;
                let slot = self.memory.key(key)?;
                self.memory.remove(dict, slot);
                Ok(())
            }
            DictOp::CurrentDict => self.push(Value::Dict(self.current_dict())),
            DictOp::MaxLength => {
                let dict = self.pop()?.dict()?;
                let capacity = self.memory.dict_len(dict) + SPARE_CAPACITY;
                self.push(Value::Int(
                    i32::try_from(capacity).map_err(|_| Fault::Range)?,
                ))
            }
            DictOp::CountDictStack => self.push(Value::Int(
                i32::try_from(self.dicts.len()).map_err(|_| Fault::Range)?,
            )),
        }
    }

    fn find(&mut self, key: Value) -> Outcome<Option<(usize, Value)>> {
        let slot = self.memory.key(key)?;
        Ok(self
            .dicts
            .iter()
            .rev()
            .find_map(|dict| self.memory.lookup(*dict, slot).map(|value| (*dict, value))))
    }

    fn where_op(&mut self) -> Outcome<()> {
        let key = self.pop()?;
        match self.find(key)? {
            Some((dict, _)) => {
                self.push(Value::Dict(dict))?;
                self.push(Value::Bool(true))
            }
            None => self.push(Value::Bool(false)),
        }
    }
}
