use crunch_core::BoxError;

use super::bits::Bits;
use super::checksum::FileCheck;
use super::crunch::uncrunch;
use super::diff::{shift_windows, undiff2, undiff3, undiff4, unshift};
use super::header::Method;
use super::lpc::Lpc;

const FAST_WINDOW: usize = 32;
const TURBO_WINDOW: usize = 256;
const MAX_LOOPS: usize = 20;
const INITIAL_FIX: i16 = 8;
const HALF_BITS: u32 = 16;

struct Params {
    words: usize,
    loops: i16,
    bd4_loops: i16,
    order: usize,
}

pub struct Decoder {
    method: Method,
    params: Params,
    previous: [i16; MAX_LOOPS],
    count: i16,
    bd4_count: i16,
    shift: i16,
    used_shift: i16,
    fix: i16,
    lpc: Lpc,
}

impl Decoder {
    pub fn new(method: Method) -> Self {
        let params = match method {
            Method::Turbo => Params {
                words: 4096,
                loops: 3,
                bd4_loops: 0,
                order: 0,
            },
            Method::Fast => Params {
                words: 1024,
                loops: 20,
                bd4_loops: 20,
                order: 0,
            },
            Method::Standard => Params {
                words: 4096,
                loops: 3,
                bd4_loops: 3,
                order: 8,
            },
            Method::Max => Params {
                words: 4096,
                loops: 3,
                bd4_loops: 5,
                order: 128,
            },
        };
        Self {
            method,
            params,
            previous: [0; MAX_LOOPS],
            count: 0,
            bd4_count: 0,
            shift: 0,
            used_shift: 0,
            fix: INITIAL_FIX,
            lpc: Lpc::new(),
        }
    }

    pub fn block_words(&self) -> usize {
        self.params.words
    }

    pub fn block(
        &mut self,
        bits: &mut Bits<'_>,
        words: usize,
        check: &mut FileCheck,
    ) -> Result<Vec<i16>, BoxError> {
        match self.method {
            Method::Turbo => self.turbo(bits, words, check),
            Method::Fast | Method::Standard | Method::Max => self.fast(bits, words, check),
        }
    }

    fn turbo(
        &mut self,
        bits: &mut Bits<'_>,
        words: usize,
        check: &mut FileCheck,
    ) -> Result<Vec<i16>, BoxError> {
        self.count = loop_count(bits, self.count, self.params.loops)?;
        let mut buffer = vec![0; words];
        uncrunch(bits, &mut self.fix, &mut buffer, TURBO_WINDOW)?;
        for level in (0..usize::try_from(self.count)?).rev() {
            if level == 0 {
                check.words(&buffer);
            }
            undiff2(&mut buffer, self.previous_at(level)?);
        }
        Ok(buffer)
    }

    fn fast(
        &mut self,
        bits: &mut Bits<'_>,
        words: usize,
        check: &mut FileCheck,
    ) -> Result<Vec<i16>, BoxError> {
        let shifts = self.shifts(bits, words)?;
        let bd4 = bits.flag()?;
        let methods = if bd4 {
            self.bd4_count = loop_count(bits, self.bd4_count, self.params.bd4_loops)?;
            vec![None; usize::try_from(self.bd4_count)?]
        } else {
            self.count = loop_count(bits, self.count, self.params.loops)?;
            (0..self.count)
                .map(|_| bits.flag().map(Some))
                .collect::<Result<_, _>>()?
        };
        let flags = self.lpc_flags(bits)?;
        let mut buffer = vec![0; words];
        uncrunch(bits, &mut self.fix, &mut buffer, FAST_WINDOW)?;
        if self.params.order > 0 {
            self.lpc.decode(&mut buffer, self.params.order, flags)?;
        }
        for (level, method) in methods.iter().enumerate().rev() {
            let previous = self.previous_at(level)?;
            match method {
                None => undiff4(&mut buffer, previous),
                Some(false) => undiff2(&mut buffer, previous),
                Some(true) => undiff3(&mut buffer, previous),
            }
        }
        if let Some(shifts) = shifts {
            unshift(&mut buffer, &shifts)?;
        }
        check.words(&buffer);
        Ok(buffer)
    }

    fn lpc_flags(&self, bits: &mut Bits<'_>) -> Result<u32, BoxError> {
        if self.params.order == 0 || !bits.flag()? {
            return Ok(0);
        }
        let low = u32::from(bits.read(HALF_BITS)?);
        Ok(low | u32::from(bits.read(HALF_BITS)?) << HALF_BITS)
    }

    fn shifts(&mut self, bits: &mut Bits<'_>, words: usize) -> Result<Option<Vec<i16>>, BoxError> {
        if !bits.flag()? {
            return Ok(None);
        }
        let windows = shift_windows(words);
        let mut shifts = Vec::with_capacity(windows);
        while bits.flag()? {
            let span = windows
                .checked_sub(shifts.len() + 1)
                .ok_or("the compressed audio has an invalid shift position")?;
            let width = usize::BITS - span.leading_zeros();
            let position = shifts.len() + usize::from(bits.read(width)?);
            let next = if self.shift == 0 {
                self.used_shift = bits.diff(self.used_shift)?;
                self.used_shift
            } else {
                bits.diff(0)?
            };
            if position > windows {
                return Err("the compressed audio has an invalid shift position".into());
            }
            shifts.resize(position, self.shift);
            self.shift = next;
        }
        shifts.resize(windows, self.shift);
        Ok(Some(shifts))
    }

    fn previous_at(&mut self, level: usize) -> Result<&mut i16, BoxError> {
        self.previous
            .get_mut(level)
            .ok_or_else(|| "the compressed audio has too many difference passes".into())
    }
}

fn loop_count(bits: &mut Bits<'_>, previous: i16, limit: i16) -> Result<i16, BoxError> {
    Some(bits.diff(previous)?)
        .filter(|count| (0..=limit).contains(count))
        .ok_or_else(|| "the compressed audio has an invalid loop count".into())
}
