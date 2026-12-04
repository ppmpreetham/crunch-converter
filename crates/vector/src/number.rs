use std::fmt::{self, Display, Formatter};

use super::config::{COORDINATE_SCALE, FACTOR_SCALE};

#[derive(Clone, Copy)]
pub struct Num(pub f64);

#[derive(Clone, Copy)]
pub struct Fine(pub f64);

fn write_rounded(formatter: &mut Formatter<'_>, value: f64, scale: f64) -> fmt::Result {
    let rounded = (value * scale).round() / scale;
    if rounded.is_finite() && rounded != 0.0 {
        write!(formatter, "{rounded}")
    } else {
        formatter.write_str("0")
    }
}

impl Display for Num {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write_rounded(formatter, self.0, COORDINATE_SCALE)
    }
}

impl Display for Fine {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write_rounded(formatter, self.0, FACTOR_SCALE)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is clamped to 0..=255 before the cast"
)]
pub fn unit_to_byte(unit: f64) -> u8 {
    (unit.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the value is checked against the i32 range before the cast"
)]
pub fn to_i32(value: f64) -> Option<i32> {
    let truncated = value.trunc();
    (truncated >= f64::from(i32::MIN) && truncated <= f64::from(i32::MAX))
        .then_some(truncated as i32)
}

pub fn count_to_f64(count: usize) -> f64 {
    u32::try_from(count).map_or(f64::from(u32::MAX), f64::from)
}
