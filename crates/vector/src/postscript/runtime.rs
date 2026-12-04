use std::mem;

use crunch_core::BoxError;

use super::op::{ControlOp, OPERATORS, Op};
use super::scanner::{Encoding, Scanner, Token};
use super::value::{Fault, Key, Memory, Outcome, Span, Value};
use crate::config::{
    MAX_NESTING, PS_CALL_DEPTH, PS_DICTIONARY_DEPTH, PS_OPERATION_BUDGET, PS_STACK_DEPTH,
};
use crate::geometry::Matrix;
use crate::number::to_i32;

const ENCODING_SIZE: usize = 256;

#[derive(Clone, Copy)]
pub struct ImageSpec {
    pub width: usize,
    pub height: usize,
    pub bits: usize,
    pub components: usize,
    pub matrix: Matrix,
    pub mask: bool,
}

pub struct Feed {
    spec: ImageSpec,
    body: Value,
    data: Vec<u8>,
    awaiting: bool,
}

pub enum Work {
    Operator(Op),
    Render(ImageSpec, Vec<u8>),
}

pub fn needed(spec: &ImageSpec) -> usize {
    spec.width
        .saturating_mul(spec.bits)
        .saturating_mul(spec.components)
        .div_ceil(8)
        .saturating_mul(spec.height)
}

pub enum Frame {
    Source,
    Proc {
        span: Span,
        position: usize,
    },
    Repeat {
        remaining: usize,
        body: Value,
    },
    For {
        current: f64,
        step: f64,
        limit: f64,
        integer: bool,
        body: Value,
    },
    Loop {
        body: Value,
    },
    ForAll {
        items: Vec<Value>,
        arity: usize,
        position: usize,
        body: Value,
    },
    Stopped,
    Image(Box<Feed>),
}

enum Action {
    Pop,
    Read,
    Element(Value),
    Call(Value),
    CallWith(Vec<Value>, Value),
    Stopped,
    Feed,
}

pub struct Core<'a> {
    pub memory: Memory,
    pub operands: Vec<Value>,
    frames: Vec<Frame>,
    pub dicts: Vec<usize>,
    scanner: Scanner<'a>,
    system: usize,
    pub user: usize,
    pub fonts: usize,
    finished: bool,
    fault: Option<Fault>,
    pub seed: u32,
    budget: usize,
    work: Option<Work>,
}

impl<'a> Core<'a> {
    pub fn new(source: &'a [u8]) -> Outcome<Self> {
        let mut memory = Memory::default();
        let system = memory.new_dict()?;
        let user = memory.new_dict()?;
        let fonts = memory.new_dict()?;
        let mut machine = Self {
            memory,
            operands: Vec::new(),
            frames: Vec::new(),
            dicts: vec![system, user],
            scanner: Scanner::new(source),
            system,
            user,
            fonts,
            finished: false,
            fault: None,
            seed: 1,
            budget: 0,
            work: None,
        };
        machine.install()?;
        Ok(machine)
    }

    fn install(&mut self) -> Outcome<()> {
        OPERATORS.iter().try_for_each(|(name, op)| {
            let id = self.memory.intern(name);
            self.memory
                .store(self.system, Value::Name(id, false), Value::Operator(*op))
        })?;
        let notdef = Value::Name(self.memory.intern(".notdef"), false);
        let encoding = self.memory.new_array(vec![notdef; ENCODING_SIZE])?;
        for name in ["StandardEncoding", "ISOLatin1Encoding"] {
            self.define(self.system, name, Value::Array(encoding))?;
        }
        for name in [
            "statusdict",
            "errordict",
            "$error",
            "globaldict",
            "serverdict",
        ] {
            let dict = self.memory.new_dict()?;
            self.define(self.system, name, Value::Dict(dict))?;
        }
        self.define(self.system, "systemdict", Value::Dict(self.system))?;
        self.define(self.system, "userdict", Value::Dict(self.user))?;
        self.define(self.system, "FontDirectory", Value::Dict(self.fonts))?;
        self.define(self.system, "SharedFontDirectory", Value::Dict(self.fonts))
    }

    pub fn define(&mut self, dict: usize, name: &str, value: Value) -> Outcome<()> {
        let id = self.memory.intern(name);
        self.memory.store(dict, Value::Name(id, false), value)
    }

    pub fn start(&mut self) {
        self.frames.push(Frame::Source);
    }

    pub fn running(&self) -> bool {
        !self.finished && !self.frames.is_empty()
    }

    pub fn tick(&mut self) -> Result<(), BoxError> {
        self.budget += 1;
        if self.budget > PS_OPERATION_BUDGET {
            return Err("the PostScript program runs for too long".into());
        }
        Ok(())
    }

    pub fn drain(
        &mut self,
        mut handle: impl FnMut(&mut Self, Work) -> Outcome<()>,
    ) -> Result<Outcome<()>, BoxError> {
        while let Some(work) = self.work.take() {
            self.tick()?;
            if let Err(fault) = handle(self, work) {
                return Ok(Err(fault));
            }
        }
        Ok(Ok(()))
    }

    pub fn failure(&self) -> Option<String> {
        self.fault.as_ref().map(ToString::to_string)
    }

    pub fn end_page(&mut self) {
        self.finished = true;
    }

    pub fn read_source(&mut self, encoding: Encoding, count: usize) -> Vec<u8> {
        self.scanner.read(encoding, count)
    }

    pub fn read_source_line(&mut self) -> Vec<u8> {
        self.scanner.read_line()
    }

    pub fn raise(&mut self, fault: Fault) {
        while let Some(frame) = self.frames.pop() {
            if matches!(frame, Frame::Stopped) {
                self.operands.push(Value::Bool(true));
                return;
            }
        }
        self.fault = Some(fault);
        self.finished = true;
    }

    pub fn push(&mut self, value: Value) -> Outcome<()> {
        if self.operands.len() >= PS_STACK_DEPTH {
            return Err(Fault::Limit);
        }
        self.operands.push(value);
        Ok(())
    }

    pub fn pop(&mut self) -> Outcome<Value> {
        self.operands.pop().ok_or(Fault::Stack)
    }

    pub fn pop_number(&mut self) -> Outcome<f64> {
        self.pop()?.number()
    }

    pub fn pop_point(&mut self) -> Outcome<(f64, f64)> {
        let y = self.pop_number()?;
        let x = self.pop_number()?;
        Ok((x, y))
    }

    pub fn pop_count(&mut self) -> Outcome<usize> {
        self.pop()?.count()
    }

    pub fn call(&mut self, body: Value) -> Outcome<()> {
        if self.frames.len() >= PS_CALL_DEPTH {
            return Err(Fault::Limit);
        }
        match body {
            Value::Array(span) if span.executable => {
                if span.length > 0 {
                    self.frames.push(Frame::Proc { span, position: 0 });
                }
                Ok(())
            }
            other => self.execute(other),
        }
    }

    pub fn execute(&mut self, value: Value) -> Outcome<()> {
        match value {
            Value::Array(span) if span.executable => self.call(value),
            Value::Name(id, true) => self.execute_name(id),
            Value::Operator(op) => {
                self.work = Some(Work::Operator(op));
                Ok(())
            }
            Value::String(span) if span.executable => Err(Fault::Unsupported("executable strings")),
            other => self.push(other),
        }
    }

    fn element(&mut self, value: Value) -> Outcome<()> {
        match value {
            Value::Name(id, true) => self.execute_name(id),
            Value::Operator(op) => {
                self.work = Some(Work::Operator(op));
                Ok(())
            }
            other => self.push(other),
        }
    }

    pub fn resolve(&self, id: usize) -> Option<Value> {
        let key = Key::Name(id);
        self.dicts
            .iter()
            .rev()
            .find_map(|dict| self.memory.lookup(*dict, key))
    }

    fn execute_name(&mut self, id: usize) -> Outcome<()> {
        let value = self
            .resolve(id)
            .ok_or_else(|| Fault::Undefined(self.memory.name(id).to_owned()))?;
        self.execute(value)
    }

    pub fn step(&mut self) -> Outcome<()> {
        match self.advance()? {
            Action::Pop => {
                self.frames.pop();
                Ok(())
            }
            Action::Read => match self.scanner.next() {
                Ok(Some(token)) => self.token(token),
                Ok(None) => {
                    self.frames.pop();
                    Ok(())
                }
                Err(_) => Err(Fault::Unsupported("syntax")),
            },
            Action::Element(value) => self.element(value),
            Action::Call(body) => self.call(body),
            Action::CallWith(values, body) => {
                values.into_iter().try_for_each(|value| self.push(value))?;
                self.call(body)
            }
            Action::Stopped => {
                self.frames.pop();
                self.push(Value::Bool(false))
            }
            Action::Feed => self.feed(),
        }
    }

    fn advance(&mut self) -> Outcome<Action> {
        let Some(frame) = self.frames.last_mut() else {
            return Ok(Action::Pop);
        };
        Ok(match frame {
            Frame::Source => Action::Read,
            Frame::Proc { span, position } => {
                let value = self.memory.element(*span, *position)?;
                *position += 1;
                if *position >= span.length {
                    self.frames.pop();
                }
                Action::Element(value)
            }
            Frame::Repeat { remaining, body } => {
                if *remaining == 0 {
                    Action::Pop
                } else {
                    *remaining -= 1;
                    Action::Call(*body)
                }
            }
            Frame::For {
                current,
                step,
                limit,
                integer,
                body,
            } => {
                let done = if *step >= 0.0 {
                    *current > *limit
                } else {
                    *current < *limit
                };
                if done {
                    Action::Pop
                } else {
                    let value = if *integer {
                        to_i32(*current).map_or(Value::Real(*current), Value::Int)
                    } else {
                        Value::Real(*current)
                    };
                    *current += *step;
                    Action::CallWith(vec![value], *body)
                }
            }
            Frame::Loop { body } => Action::Call(*body),
            Frame::ForAll {
                items,
                arity,
                position,
                body,
            } => match items.get(*position..*position + *arity) {
                Some(values) => {
                    let values = values.to_vec();
                    *position += *arity;
                    Action::CallWith(values, *body)
                }
                None => Action::Pop,
            },
            Frame::Stopped => Action::Stopped,
            Frame::Image(_) => Action::Feed,
        })
    }

    fn token(&mut self, token: Token) -> Outcome<()> {
        let value = self.token_value(token, 0)?;
        match value {
            Value::Name(id, true) => self.execute_name(id),
            other => self.push(other),
        }
    }

    fn token_value(&mut self, token: Token, depth: usize) -> Outcome<Value> {
        Ok(match token {
            Token::Int(value) => Value::Int(value),
            Token::Real(value) => Value::Real(value),
            Token::String(bytes) => Value::String(self.memory.new_string(bytes)?),
            Token::Literal(name) => Value::Name(self.memory.intern(&name), false),
            Token::Name(name) => Value::Name(self.memory.intern(&name), true),
            Token::Immediate(name) => {
                let id = self.memory.intern(&name);
                self.resolve(id).ok_or(Fault::Undefined(name))?
            }
            Token::ProcStart => self.procedure(depth + 1)?,
            Token::ProcEnd => return Err(Fault::Unsupported("syntax")),
        })
    }

    fn procedure(&mut self, depth: usize) -> Outcome<Value> {
        if depth > MAX_NESTING * 4 {
            return Err(Fault::Limit);
        }
        let mut values = Vec::new();
        loop {
            match self.scanner.next() {
                Ok(Some(Token::ProcEnd)) => break,
                Ok(Some(token)) => values.push(self.token_value(token, depth)?),
                Ok(None) | Err(_) => return Err(Fault::Unsupported("syntax")),
            }
        }
        let span = self.memory.new_array(values)?;
        Ok(Value::Array(Span {
            executable: true,
            ..span
        }))
    }

    pub fn control(&mut self, op: ControlOp) -> Outcome<()> {
        match op {
            ControlOp::Exec => {
                let value = self.pop()?;
                self.execute(value)
            }
            ControlOp::If => {
                let body = self.pop()?;
                if self.pop()?.boolean()? {
                    self.call(body)?;
                }
                Ok(())
            }
            ControlOp::IfElse => {
                let otherwise = self.pop()?;
                let then = self.pop()?;
                let body = if self.pop()?.boolean()? {
                    then
                } else {
                    otherwise
                };
                self.call(body)
            }
            ControlOp::Repeat => {
                let body = self.pop()?;
                let remaining = self.pop_count()?;
                self.enter(Frame::Repeat { remaining, body })
            }
            ControlOp::For => self.for_loop(),
            ControlOp::Loop => {
                let body = self.pop()?;
                self.enter(Frame::Loop { body })
            }
            ControlOp::Exit => self.exit(),
            ControlOp::Stop => Err(Fault::Unsupported("stop")),
            ControlOp::Stopped => {
                let body = self.pop()?;
                self.enter(Frame::Stopped)?;
                self.call(body)
            }
            ControlOp::ForAll => self.for_all(),
            ControlOp::Quit => {
                self.finished = true;
                Ok(())
            }
        }
    }

    pub fn enter(&mut self, frame: Frame) -> Outcome<()> {
        if self.frames.len() >= PS_CALL_DEPTH {
            return Err(Fault::Limit);
        }
        self.frames.push(frame);
        Ok(())
    }

    fn for_loop(&mut self) -> Outcome<()> {
        let body = self.pop()?;
        let limit = self.pop()?;
        let step = self.pop()?;
        let initial = self.pop()?;
        let integer = matches!((initial, step), (Value::Int(_), Value::Int(_)));
        self.enter(Frame::For {
            current: initial.number()?,
            step: step.number()?,
            limit: limit.number()?,
            integer,
            body,
        })
    }

    fn exit(&mut self) -> Outcome<()> {
        while let Some(frame) = self.frames.last() {
            match frame {
                Frame::Source | Frame::Stopped => return Err(Fault::Unsupported("invalidexit")),
                Frame::Repeat { .. }
                | Frame::For { .. }
                | Frame::Loop { .. }
                | Frame::ForAll { .. } => {
                    self.frames.pop();
                    return Ok(());
                }
                Frame::Proc { .. } | Frame::Image(_) => {
                    self.frames.pop();
                }
            }
        }
        Ok(())
    }

    fn for_all(&mut self) -> Outcome<()> {
        let body = self.pop()?;
        let (items, arity) = match self.pop()? {
            Value::Array(span) => (self.memory.elements(span).to_vec(), 1),
            Value::String(span) => (
                self.memory
                    .bytes(span)
                    .iter()
                    .map(|byte| Value::Int(i32::from(*byte)))
                    .collect(),
                1,
            ),
            Value::Dict(dict) => (
                self.memory
                    .entries(dict)
                    .into_iter()
                    .flat_map(|(key, value)| [key, value])
                    .collect(),
                2,
            ),
            _ => return Err(Fault::Type),
        };
        self.enter(Frame::ForAll {
            items,
            arity,
            position: 0,
            body,
        })
    }

    pub fn begin(&mut self, dict: usize) -> Outcome<()> {
        if self.dicts.len() >= PS_DICTIONARY_DEPTH {
            return Err(Fault::Limit);
        }
        self.dicts.push(dict);
        Ok(())
    }

    pub fn current_dict(&self) -> usize {
        self.dicts.last().copied().unwrap_or(self.user)
    }

    pub fn feed(&mut self) -> Outcome<()> {
        let Some(Frame::Image(feed)) = self.frames.last_mut() else {
            return Ok(());
        };
        let mut exhausted = false;
        if feed.awaiting {
            feed.awaiting = false;
            let chunk = match self.operands.pop() {
                Some(Value::String(span)) => self.memory.bytes(span).to_vec(),
                _ => Vec::new(),
            };
            exhausted = chunk.is_empty();
            feed.data.extend_from_slice(&chunk);
        }
        if exhausted || feed.data.len() >= needed(&feed.spec) {
            let (spec, data) = (feed.spec, mem::take(&mut feed.data));
            self.frames.pop();
            self.work = Some(Work::Render(spec, data));
            return Ok(());
        }
        feed.awaiting = true;
        let body = feed.body;
        self.call(body)
    }

    pub fn feed_image(&mut self, spec: ImageSpec, body: Value) -> Outcome<()> {
        self.enter(Frame::Image(Box::new(Feed {
            spec,
            body,
            data: Vec::with_capacity(needed(&spec)),
            awaiting: false,
        })))
    }

    pub fn discard(&mut self, count: u8) -> Outcome<()> {
        (0..count).try_for_each(|_| self.pop().map(|_| ()))
    }

    pub fn read_matrix(&self, span: Span) -> Outcome<Matrix> {
        let values = self
            .memory
            .elements(span)
            .iter()
            .map(Value::number)
            .collect::<Outcome<Vec<f64>>>()?;
        Matrix::from_slice(&values).ok_or(Fault::Range)
    }

    pub fn write_matrix(&mut self, span: Span, matrix: Matrix) -> Outcome<()> {
        [matrix.a, matrix.b, matrix.c, matrix.d, matrix.e, matrix.f]
            .into_iter()
            .enumerate()
            .try_for_each(|(index, value)| {
                self.memory.set_element(span, index, Value::Real(value))
            })?;
        self.push(Value::Array(span))
    }

    pub fn new_matrix(&mut self, matrix: Matrix) -> Outcome<()> {
        let span = self.memory.new_array(vec![Value::Null; 6])?;
        self.write_matrix(span, matrix)
    }

    pub fn pop_matrix_target(&mut self) -> Option<Span> {
        let Some(Value::Array(span)) = self.operands.last().copied() else {
            return None;
        };
        self.operands.pop();
        Some(span)
    }

    pub fn top_is_dict(&self) -> bool {
        matches!(self.operands.last(), Some(Value::Dict(_)))
    }
}
