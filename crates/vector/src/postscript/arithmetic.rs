use super::op::{LogicOp, MathOp, StackOp};
use super::runtime::Core;
use super::value::{Fault, Outcome, Value};
use crate::number::to_i32;

fn arithmetic(
    left: Value,
    right: Value,
    integer: fn(i32, i32) -> Option<i32>,
    real: fn(f64, f64) -> f64,
) -> Outcome<Value> {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => {
            Ok(integer(a, b)
                .map_or_else(|| Value::Real(real(f64::from(a), f64::from(b))), Value::Int))
        }
        _ => Ok(Value::Real(real(left.number()?, right.number()?))),
    }
}

fn rounded(value: Value, round: fn(f64) -> f64) -> Outcome<Value> {
    match value {
        Value::Int(_) => Ok(value),
        other => Ok(Value::Real(round(other.number()?))),
    }
}

impl Core<'_> {
    pub fn stack(&mut self, op: StackOp) -> Outcome<()> {
        match op {
            StackOp::Pop => self.pop().map(|_| ()),
            StackOp::Exch => {
                let top = self.pop()?;
                let below = self.pop()?;
                self.push(top)?;
                self.push(below)
            }
            StackOp::Dup => {
                let top = *self.operands.last().ok_or(Fault::Stack)?;
                self.push(top)
            }
            StackOp::Copy => self.copy(),
            StackOp::Index => {
                let depth = self.pop_count()?;
                let position = self
                    .operands
                    .len()
                    .checked_sub(depth + 1)
                    .ok_or(Fault::Stack)?;
                let value = *self.operands.get(position).ok_or(Fault::Stack)?;
                self.push(value)
            }
            StackOp::Roll => self.roll(),
            StackOp::Clear => {
                self.operands.clear();
                Ok(())
            }
            StackOp::Count => {
                let count = i32::try_from(self.operands.len()).map_err(|_| Fault::Range)?;
                self.push(Value::Int(count))
            }
            StackOp::Mark => self.push(Value::Mark),
            StackOp::ClearToMark => {
                let mark = self.mark_position()?;
                self.operands.truncate(mark);
                Ok(())
            }
            StackOp::CountToMark => {
                let mark = self.mark_position()?;
                let count =
                    i32::try_from(self.operands.len() - mark - 1).map_err(|_| Fault::Range)?;
                self.push(Value::Int(count))
            }
        }
    }

    pub fn mark_position(&self) -> Outcome<usize> {
        self.operands
            .iter()
            .rposition(|value| matches!(value, Value::Mark))
            .ok_or(Fault::Stack)
    }

    fn copy(&mut self) -> Outcome<()> {
        match self.pop()? {
            Value::Int(count) => {
                let count = usize::try_from(count).map_err(|_| Fault::Range)?;
                let start = self.operands.len().checked_sub(count).ok_or(Fault::Stack)?;
                let copied = self.operands.get(start..).unwrap_or_default().to_vec();
                copied.into_iter().try_for_each(|value| self.push(value))
            }
            Value::Array(target) => {
                let source = self.pop()?.array()?;
                let values = self.memory.elements(source).to_vec();
                values.iter().enumerate().try_for_each(|(index, value)| {
                    self.memory.set_element(target, index, *value)
                })?;
                self.push(Value::Array(target.prefix(values.len())))
            }
            Value::Dict(target) => {
                let source = self.pop()?.dict()?;
                self.memory
                    .entries(source)
                    .into_iter()
                    .try_for_each(|(key, value)| self.memory.store(target, key, value))?;
                self.push(Value::Dict(target))
            }
            _ => Err(Fault::Type),
        }
    }

    fn roll(&mut self) -> Outcome<()> {
        let shift = self.pop()?.integer()?;
        let count = self.pop_count()?;
        let start = self.operands.len().checked_sub(count).ok_or(Fault::Stack)?;
        if count > 0 {
            let amount =
                usize::try_from(shift.rem_euclid(i32::try_from(count).map_err(|_| Fault::Range)?))
                    .map_err(|_| Fault::Range)?;
            if let Some(slice) = self.operands.get_mut(start..) {
                slice.rotate_right(amount);
            }
        }
        Ok(())
    }

    pub fn math(&mut self, op: MathOp) -> Outcome<()> {
        let value = match op {
            MathOp::Add
            | MathOp::Sub
            | MathOp::Mul
            | MathOp::Div
            | MathOp::Idiv
            | MathOp::Mod
            | MathOp::Atan => {
                let right = self.pop()?;
                let left = self.pop()?;
                binary(op, left, right)?
            }
            MathOp::Rand => {
                self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                Value::Int(i32::try_from(self.seed >> 1).map_err(|_| Fault::Range)?)
            }
            MathOp::Srand => {
                self.seed = u32::from_ne_bytes(self.pop()?.integer()?.to_ne_bytes());
                return Ok(());
            }
            MathOp::Rrand => Value::Int(i32::from_ne_bytes(self.seed.to_ne_bytes())),
            _ => {
                let operand = self.pop()?;
                unary(op, operand)?
            }
        };
        self.push(value)
    }

    pub fn logic(&mut self, op: LogicOp) -> Outcome<()> {
        let value = match op {
            LogicOp::True => Value::Bool(true),
            LogicOp::False => Value::Bool(false),
            LogicOp::Not => match self.pop()? {
                Value::Bool(flag) => Value::Bool(!flag),
                Value::Int(number) => Value::Int(!number),
                _ => return Err(Fault::Type),
            },
            LogicOp::Eq | LogicOp::Ne => {
                let right = self.pop()?;
                let left = self.pop()?;
                Value::Bool(self.equal(left, right) == (op == LogicOp::Eq))
            }
            LogicOp::Gt | LogicOp::Ge | LogicOp::Lt | LogicOp::Le => {
                let right = self.pop()?;
                let left = self.pop()?;
                Value::Bool(self.compare(op, left, right)?)
            }
            LogicOp::And | LogicOp::Or | LogicOp::Xor | LogicOp::Bitshift => {
                let right = self.pop()?;
                let left = self.pop()?;
                bitwise(op, left, right)?
            }
        };
        self.push(value)
    }

    fn equal(&self, left: Value, right: Value) -> bool {
        match (left, right) {
            (Value::Int(_) | Value::Real(_), Value::Int(_) | Value::Real(_)) => {
                left.number().ok() == right.number().ok()
            }
            (Value::String(_) | Value::Name(..), Value::String(_) | Value::Name(..)) => {
                self.memory.text(left) == self.memory.text(right)
            }
            (Value::Array(a), Value::Array(b)) => {
                a.id == b.id && a.start == b.start && a.length == b.length
            }
            _ => left == right,
        }
    }

    fn compare(&self, op: LogicOp, left: Value, right: Value) -> Outcome<bool> {
        let ordering = match (left, right) {
            (Value::String(_), Value::String(_)) => {
                self.memory.text(left).cmp(&self.memory.text(right))
            }
            _ => left
                .number()?
                .partial_cmp(&right.number()?)
                .ok_or(Fault::Range)?,
        };
        Ok(match op {
            LogicOp::Gt => ordering.is_gt(),
            LogicOp::Ge => ordering.is_ge(),
            LogicOp::Lt => ordering.is_lt(),
            _ => ordering.is_le(),
        })
    }
}

fn binary(op: MathOp, left: Value, right: Value) -> Outcome<Value> {
    match op {
        MathOp::Add => arithmetic(left, right, i32::checked_add, |a, b| a + b),
        MathOp::Sub => arithmetic(left, right, i32::checked_sub, |a, b| a - b),
        MathOp::Mul => arithmetic(left, right, i32::checked_mul, |a, b| a * b),
        MathOp::Div => {
            let divisor = right.number()?;
            if divisor == 0.0 {
                return Err(Fault::Range);
            }
            Ok(Value::Real(left.number()? / divisor))
        }
        MathOp::Idiv => Ok(Value::Int(
            left.integer()?
                .checked_div(right.integer()?)
                .ok_or(Fault::Range)?,
        )),
        MathOp::Mod => Ok(Value::Int(
            left.integer()?
                .checked_rem(right.integer()?)
                .ok_or(Fault::Range)?,
        )),
        _ => {
            let angle = left.number()?.atan2(right.number()?).to_degrees();
            Ok(Value::Real(if angle < 0.0 { angle + 360.0 } else { angle }))
        }
    }
}

fn unary(op: MathOp, operand: Value) -> Outcome<Value> {
    let real = |value: f64| Ok(Value::Real(value));
    match op {
        MathOp::Neg => match operand {
            Value::Int(number) => Ok(number
                .checked_neg()
                .map_or(Value::Real(-f64::from(number)), Value::Int)),
            other => real(-other.number()?),
        },
        MathOp::Abs => match operand {
            Value::Int(number) => Ok(number
                .checked_abs()
                .map_or(Value::Real(f64::from(number).abs()), Value::Int)),
            other => real(other.number()?.abs()),
        },
        MathOp::Ceiling => rounded(operand, f64::ceil),
        MathOp::Floor => rounded(operand, f64::floor),
        MathOp::Round => rounded(operand, |value| (value + 0.5).floor()),
        MathOp::Truncate => rounded(operand, f64::trunc),
        MathOp::Sqrt => real(operand.number()?.max(0.0).sqrt()),
        MathOp::Sin => real(operand.number()?.to_radians().sin()),
        MathOp::Cos => real(operand.number()?.to_radians().cos()),
        MathOp::Exp => real(operand.number()?.exp()),
        MathOp::Ln => real(operand.number()?.ln()),
        MathOp::Log => real(operand.number()?.log10()),
        MathOp::Cvi => Ok(Value::Int(to_i32(operand.number()?).ok_or(Fault::Range)?)),
        _ => real(operand.number()?),
    }
}

fn bitwise(op: LogicOp, left: Value, right: Value) -> Outcome<Value> {
    match (op, left, right) {
        (LogicOp::And, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a && b)),
        (LogicOp::Or, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a || b)),
        (LogicOp::Xor, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a ^ b)),
        (LogicOp::And, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a & b)),
        (LogicOp::Or, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a | b)),
        (LogicOp::Xor, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a ^ b)),
        (LogicOp::Bitshift, Value::Int(a), Value::Int(shift)) => {
            let amount = shift.unsigned_abs().min(31);
            Ok(Value::Int(if shift >= 0 {
                a.wrapping_shl(amount)
            } else {
                a.wrapping_shr(amount)
            }))
        }
        _ => Err(Fault::Type),
    }
}
