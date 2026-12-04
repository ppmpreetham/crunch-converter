use crunch_core::BoxError;

const MAX_ORDER: usize = 128;
const WINDOW: usize = 128;
const MAX_WINDOWS: usize = 32;
const HISTORY: usize = 4;
const SCALE_BITS: u32 = 14;
const SCALE: f64 = 16_384.0;
const SUM_STEP: usize = 16;

type Correlation = [f32; MAX_ORDER + 1];

pub struct Lpc {
    history: [Correlation; HISTORY],
    slot: usize,
    head: [i32; MAX_ORDER],
    state: [i32; MAX_ORDER + 1],
}

impl Lpc {
    pub fn new() -> Self {
        Self {
            history: [[0.0; MAX_ORDER + 1]; HISTORY],
            slot: 0,
            head: [0; MAX_ORDER],
            state: [0; MAX_ORDER + 1],
        }
    }

    pub fn decode(&mut self, buffer: &mut [i16], order: usize, flags: u32) -> Result<(), BoxError> {
        if order == 0 || order > MAX_ORDER || buffer.len() > WINDOW * MAX_WINDOWS {
            return Err("the LPC block layout is invalid".into());
        }
        if buffer.len() < WINDOW {
            return Ok(());
        }
        let mut wide: Vec<i32> = buffer.iter().copied().map(i32::from).collect();
        wide.chunks_mut(WINDOW)
            .zip(0_u32..)
            .for_each(|(window, index)| self.window(window, order, flags >> index & 1 == 1));
        buffer
            .iter_mut()
            .zip(wide)
            .for_each(|(word, value)| *word = low_half(value));
        Ok(())
    }

    fn window(&mut self, window: &mut [i32], order: usize, bypass: bool) {
        if bypass {
            *self = Self::new();
        } else {
            let correlation: Vec<f32> = (0..=order)
                .map(|lag| {
                    narrow(
                        self.history
                            .iter()
                            .map(|slot| f64::from(slot.get(lag).copied().unwrap_or(0.0)))
                            .fold(0.0, |sum, value| sum + value),
                    )
                })
                .collect();
            self.filter(&schur(&correlation, order), window);
        }
        if window.len() < WINDOW {
            return;
        }
        let head = self.head.get(..order).unwrap_or_default();
        if let Some(slot) = self.history.get_mut(self.slot) {
            add_cross(head, window, slot);
        }
        self.slot = (self.slot + 1) % HISTORY;
        if let Some(slot) = self.history.get_mut(self.slot) {
            autocorrelate(window, order, slot);
        }
        self.head
            .iter_mut()
            .zip(window.iter())
            .take(order)
            .for_each(|(head, sample)| *head = *sample);
    }

    fn filter(&mut self, reflections: &[i64], window: &mut [i32]) {
        for sample in window.iter_mut() {
            let mut value = *sample;
            for (index, reflection) in reflections.iter().enumerate().rev() {
                let state = i64::from(self.state.get(index).copied().unwrap_or(0));
                value = wrap(i64::from(value) - scale_down(reflection.wrapping_mul(state)));
                if let Some(next) = self.state.get_mut(index + 1) {
                    *next = wrap(state + scale_down(reflection.wrapping_mul(i64::from(value))));
                }
            }
            *sample = value;
            if let Some(first) = self.state.first_mut() {
                *first = value;
            }
        }
    }
}

fn schur(correlation: &[f32], order: usize) -> Vec<i64> {
    let mut reflections = vec![0; order];
    let Some((&energy, lags)) = correlation.split_first() else {
        return reflections;
    };
    if energy == 0.0 {
        return reflections;
    }
    let mut error = energy;
    let mut forward = lags.to_vec();
    let mut backward = lags.to_vec();
    for (step, reflection) in reflections.iter_mut().enumerate() {
        let lead = f64::from(backward.first().copied().unwrap_or(0.0));
        let ratio = -narrow(lead / f64::from(error));
        error = narrow(f64::from(error) + lead * f64::from(ratio));
        *reflection = truncate(narrow(f64::from(ratio) * SCALE));
        for index in 0..order.saturating_sub(step + 1) {
            let next = f64::from(backward.get(index + 1).copied().unwrap_or(0.0));
            let (Some(back), Some(front)) = (backward.get_mut(index), forward.get_mut(index))
            else {
                break;
            };
            *back = narrow(next + f64::from(ratio) * f64::from(*front));
            *front = narrow(f64::from(*front) + f64::from(ratio) * next);
        }
    }
    reflections
}

fn autocorrelate(window: &[i32], order: usize, target: &mut Correlation) {
    let samples: Vec<f32> = window
        .iter()
        .map(|sample| narrow(f64::from(*sample)))
        .collect();
    target
        .iter_mut()
        .take(order + 1)
        .enumerate()
        .for_each(|(lag, value)| {
            let span = samples.len().saturating_sub(lag);
            *value = accumulate(
                samples.get(..span).unwrap_or_default(),
                samples.get(lag..).unwrap_or_default(),
            );
        });
}

fn add_cross(head: &[i32], window: &[i32], target: &mut Correlation) {
    let order = head.len();
    let samples: Vec<f32> = head
        .iter()
        .chain(window.iter().take(order))
        .map(|sample| narrow(f64::from(*sample)))
        .collect();
    target
        .iter_mut()
        .take(order + 1)
        .enumerate()
        .skip(1)
        .for_each(|(lag, value)| {
            let cross = accumulate(
                samples.get(order - lag..order).unwrap_or_default(),
                samples.get(order..order + lag).unwrap_or_default(),
            );
            *value = narrow(f64::from(*value) + f64::from(cross));
        });
}

fn accumulate(first: &[f32], second: &[f32]) -> f32 {
    let product = |(left, right): (&f32, &f32)| f64::from(*left) * f64::from(*right);
    let (first_steps, first_rest) = first.as_chunks::<SUM_STEP>();
    let (second_steps, second_rest) = second.as_chunks::<SUM_STEP>();
    let total = first_steps
        .iter()
        .zip(second_steps)
        .fold(0.0, |total, (left, right)| {
            narrow(
                left.iter()
                    .zip(right)
                    .map(product)
                    .fold(f64::from(total), |sum, value| sum + value),
            )
        });
    first_rest
        .iter()
        .zip(second_rest)
        .map(product)
        .fold(total, |total, value| narrow(f64::from(total) + value))
}

fn scale_down(value: i64) -> i64 {
    if value >= 0 {
        value >> SCALE_BITS
    } else {
        (value.wrapping_neg() >> SCALE_BITS).wrapping_neg()
    }
}

fn wrap(value: i64) -> i32 {
    let [a, b, c, d, ..] = value.to_le_bytes();
    i32::from_le_bytes([a, b, c, d])
}

fn low_half(value: i32) -> i16 {
    let [a, b, ..] = value.to_le_bytes();
    i16::from_le_bytes([a, b])
}

#[allow(clippy::cast_possible_truncation)]
fn narrow(value: f64) -> f32 {
    value as f32
}

#[allow(clippy::cast_possible_truncation)]
fn truncate(value: f32) -> i64 {
    value as i64
}
